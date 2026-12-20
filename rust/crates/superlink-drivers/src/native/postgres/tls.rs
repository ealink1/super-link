//! PostgreSQL TLS 配置：sslmode 归一化与 rustls 连接器构建。
use super::*;

/// libpq 风格的 sslMode 归一化。prefer/allow 走明文：不做「先 TLS 再降级」的
/// 二次连接，行为与 libpq 在服务端允许明文时一致。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SslMode {
    Plain,
    Require,
    Verify,
}

pub(super) fn ssl_mode(config: &ConnectionConfig) -> Result<SslMode, DriverError> {
    let raw = config.ssl_mode.trim().to_ascii_lowercase();
    let raw = if raw.is_empty() {
        if config.use_ssl {
            "require".to_string()
        } else {
            "disable".to_string()
        }
    } else {
        raw
    };
    // 兼容旧版 Go 配置里的 required / disabled / preferred 等写法。
    match raw.as_str() {
        "allow" | "prefer" | "preferred" if config.use_ssl => Ok(SslMode::Require),
        "disable" | "disabled" | "allow" | "prefer" | "preferred" | "false" | "off" | "none" => {
            Ok(SslMode::Plain)
        }
        "require" | "required" | "true" | "on" | "mandatory" | "strict" | "skip-verify"
        | "insecure" => Ok(SslMode::Require),
        "verify-ca" | "verify-full" | "verify_ca" | "verify_full" => Ok(SslMode::Verify),
        other => Err(DriverError::Native(format!("未知的 sslMode：{other}"))),
    }
}

pub(super) fn tls_config(config: &ConnectionConfig) -> Result<Option<ClientConfig>, DriverError> {
    match ssl_mode(config)? {
        SslMode::Plain => Ok(None),
        // require 只加密不校验证书（与 libpq 一致），因此用接受任意证书的校验器。
        SslMode::Require => Ok(Some(build_tls(config, false)?)),
        // verify-ca 也做完整校验：rustls 无法只校验链而跳过主机名，宁可更严。
        SslMode::Verify => Ok(Some(build_tls(config, true)?)),
    }
}

fn build_tls(config: &ConnectionConfig, verify: bool) -> Result<ClientConfig, DriverError> {
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let builder = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|err| DriverError::Native(format!("TLS 初始化失败：{err}")))?;

    let builder = if verify {
        let mut roots = RootCertStore::empty();
        if !config.ssl_ca_path.trim().is_empty() {
            let pem = std::fs::read(config.ssl_ca_path.trim())
                .map_err(|err| DriverError::Native(format!("读取 CA 失败：{err}")))?;
            let certs = rustls_pemfile::certs(&mut pem.as_slice())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|err| DriverError::Native(format!("解析 CA 失败：{err}")))?;
            if certs.is_empty() {
                return Err(DriverError::Native("CA 文件没有证书".into()));
            }
            for cert in certs {
                roots
                    .add(cert)
                    .map_err(|err| DriverError::Native(format!("加载 CA 失败：{err}")))?;
            }
        } else {
            for cert in rustls_native_certs::load_native_certs().certs {
                let _ = roots.add(cert);
            }
        }
        builder.with_root_certificates(roots)
    } else {
        builder
            .dangerous()
            .with_custom_certificate_verifier(std::sync::Arc::new(AcceptAnyCerts(provider)))
    };

    let has_cert = !config.ssl_cert_path.trim().is_empty();
    let has_key = !config.ssl_key_path.trim().is_empty();
    if has_cert != has_key {
        return Err(DriverError::Native("客户端证书与私钥必须同时配置".into()));
    }
    let builder = match (has_cert, has_key) {
        (true, true) => {
            let cert_pem = std::fs::read(config.ssl_cert_path.trim())
                .map_err(|err| DriverError::Native(format!("读取客户端证书失败：{err}")))?;
            let key_pem = std::fs::read(config.ssl_key_path.trim())
                .map_err(|err| DriverError::Native(format!("读取客户端私钥失败：{err}")))?;
            let certs = rustls_pemfile::certs(&mut cert_pem.as_slice())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|err| DriverError::Native(format!("解析客户端证书失败：{err}")))?;
            let key = rustls_pemfile::private_key(&mut key_pem.as_slice())
                .map_err(|err| DriverError::Native(format!("解析客户端私钥失败：{err}")))?
                .ok_or_else(|| DriverError::Native("客户端私钥为空".into()))?;
            builder
                .with_client_auth_cert(certs, key)
                .map_err(|err| DriverError::Native(format!("客户端证书无效：{err}")))?
        }
        _ => builder.with_no_client_auth(),
    };
    Ok(builder)
}

/// sslmode=require 的语义：加密但不对证书做身份校验。
#[derive(Debug)]
struct AcceptAnyCerts(std::sync::Arc<rustls::crypto::CryptoProvider>);

impl ServerCertVerifier for AcceptAnyCerts {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}
