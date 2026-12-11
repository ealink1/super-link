use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DriverStatus {
    Missing,
    Discovered,
    Verified,
    Repair,
}
impl DriverStatus {
    pub(super) fn from_driver(driver: Option<&superlink_drivers::InstalledDriver>) -> Self {
        match driver {
            None => Self::Missing,
            Some(driver) if driver.problem.is_some() => Self::Repair,
            Some(driver) if driver.is_usable() => Self::Verified,
            Some(_) => Self::Discovered,
        }
    }
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Missing => "未安装",
            Self::Discovered => "待校验",
            Self::Verified => "已校验",
            Self::Repair => "需修复",
        }
    }
    pub(super) fn color(self, theme: Theme) -> gpui::Hsla {
        match self {
            Self::Verified => theme.success,
            Self::Repair => theme.danger,
            _ => theme.muted,
        }
    }
}
pub(super) fn matches(descriptor: &superlink_domain::Descriptor, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    descriptor.name.to_lowercase().contains(&query) || descriptor.key.contains(&query)
}
pub(super) fn family(family: superlink_domain::Family) -> &'static str {
    use superlink_domain::Family::*;
    match family {
        Sql => "关系数据库",
        Document => "文档数据库",
        Search => "搜索引擎",
        Vector => "向量数据库",
        Cache => "缓存",
        Message => "消息队列",
        Configuration => "配置服务",
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_accepts_key_name_case_and_whitespace() {
        let postgres = superlink_domain::resolve("postgres").unwrap();
        assert!(matches(postgres, " POSTGRESQL "));
        assert!(matches(postgres, "postgres"));
        assert!(!matches(postgres, "mysql"));
        assert!(matches(postgres, ""));
    }
    #[test]
    fn discovery_does_not_claim_verification() {
        let mut driver = superlink_drivers::InstalledDriver {
            kind: "postgres".into(),
            path: "agent".into(),
            revision: String::new(),
            protocol: "json-lines-v3-rust".into(),
            verified: false,
            problem: None,
        };
        assert_eq!(DriverStatus::from_driver(None), DriverStatus::Missing);
        assert_eq!(
            DriverStatus::from_driver(Some(&driver)),
            DriverStatus::Discovered
        );
        driver.verified = true;
        assert_eq!(
            DriverStatus::from_driver(Some(&driver)),
            DriverStatus::Verified
        );
        driver.problem = Some("校验失败".into());
        assert_eq!(
            DriverStatus::from_driver(Some(&driver)),
            DriverStatus::Repair
        );
    }
}
