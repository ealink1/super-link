import { databases, filterDatabases } from './data.js';

const views = {
  sql: {
    context: '数据库工作区', status: 'PostgreSQL 16 · 本地开发',
    sidebar: `<div class="sidebar-title">连接管理 <span>＋</span></div>
      <div class="tree-item"><span>⌄</span> 开发环境</div>
      <div class="tree-item indent"><img src="./assets/databases/db-postgres.svg" alt=""> localhost</div>
      <div class="tree-item indent dim">⌄ &nbsp; superlink_demo</div>
      <div class="tree-item deep dim">⌄ &nbsp; public</div>
      <div class="tree-item deep"><span class="tree-square">▦</span> events</div>
      <div class="tree-item deep selected"><span class="tree-square">▦</span> services</div>
      <div class="tree-item deep"><span class="tree-square">▦</span> deployments</div>
      <div class="tree-item indent"><img src="./assets/databases/db-mysql.svg" alt=""> mysql_local</div>
      <div class="tree-item indent"><img src="./assets/databases/db-redis.svg" alt=""> redis_cache</div>
      <div class="tree-separator"></div><div class="sidebar-title">已保存的查询</div>
      <div class="tree-item dim">▤ &nbsp; service_overview.sql</div>`,
    content: `<div class="editor-tab"><b>▤ &nbsp; service_overview.sql &nbsp; ×</b><span>＋</span></div>
      <div class="editor-tools"><span class="run-label">▷ &nbsp; 执行</span><span>格式化</span><span>查询历史</span><span>public</span></div>
      <div class="code-editor"><div class="line-numbers">1<br>2<br>3<br>4<br>5</div><pre><span class="code-comment">-- 每一个连接，都是工作的起点。</span>
<span class="code-purple">SELECT</span> name, environment, status
<span class="code-purple">FROM</span> services
<span class="code-purple">WHERE</span> status = <span class="code-string">'healthy'</span>
<span class="code-purple">ORDER BY</span> name;</pre></div>
      <div class="result-title"><span>结果 1</span><span>查询日志</span><span>3 行 · 示例结果</span></div>
      <table class="result-table"><thead><tr><th>#</th><th>name <span class="code-comment">varchar</span></th><th>environment <span class="code-comment">varchar</span></th><th>status <span class="code-comment">varchar</span></th></tr></thead><tbody><tr><td>1</td><td>api-gateway</td><td>development</td><td><span class="table-tag">healthy</span></td></tr><tr><td>2</td><td>auth-service</td><td>development</td><td><span class="table-tag">healthy</span></td></tr><tr><td>3</td><td>worker</td><td>staging</td><td><span class="table-tag">healthy</span></td></tr></tbody></table>`
  },
  shell: {
    context: '终端工作区', status: 'SSH · 开发服务器 · 示例会话',
    sidebar: `<div class="sidebar-title">主机管理 <span>＋</span></div><div class="tree-item">⌄ &nbsp; 开发环境</div><div class="tree-item indent selected">⌘ &nbsp; dev-server</div><div class="tree-item indent">⌘ &nbsp; staging</div><div class="tree-separator"></div><div class="sidebar-title">文件浏览 · SFTP</div><div class="tree-item">⌄ &nbsp; /home/dev</div><div class="tree-item indent">▱ &nbsp; workspace</div><div class="tree-item indent">▱ &nbsp; logs</div><div class="tree-item indent">▤ &nbsp; deploy.sh</div><div class="tree-separator"></div><div class="tree-item dim">⌘ &nbsp; 本地终端</div>`,
    content: `<div class="editor-tab"><b>⌘ &nbsp; dev-server &nbsp; ×</b><span>本地终端 &nbsp; ＋</span></div><div class="editor-tools"><span class="run-label">SSH 会话</span><span>SFTP 文件</span><span>资源监控</span></div><div class="shell-view"><p class="terminal-muted">SuperLink · 远程终端示意</p><p><span class="accent">dev@dev-server</span> ~/workspace</p><p>❯ docker compose ps</p><pre class="terminal-output">NAME           SERVICE        STATUS
api-gateway    gateway        <b>Up 2 hours</b>
auth-service   auth           <b>Up 2 hours</b>
worker         worker         <b>Up 2 hours</b></pre><p><span class="accent">dev@dev-server</span> ~/workspace</p><p>❯ tail -n 2 logs/app.log</p><p class="terminal-muted">[INFO] Database connection established.<br>[INFO] All services are ready.</p><p><span class="accent">❯</span> <span class="cursor-block"></span></p></div>`
  },
  note: {
    context: '笔记工作区', status: 'Markdown · 工作笔记 · 示例内容',
    sidebar: `<div class="sidebar-title">我的笔记 <span>＋</span></div><div class="tree-item">⌄ &nbsp; 工作日志</div><div class="tree-item indent selected">▤ &nbsp; 服务排障记录</div><div class="tree-item indent">▤ &nbsp; 常用 SQL</div><div class="tree-item">▱ &nbsp; 项目文档</div><div class="tree-item">▱ &nbsp; 学习笔记</div><div class="tree-separator"></div><div class="sidebar-title">标签</div><div class="tree-item dim"># &nbsp; 运维</div><div class="tree-item dim"># &nbsp; PostgreSQL</div><div class="tree-item dim"># &nbsp; 工作日志</div>`,
    content: `<div class="editor-tab"><b>▧ &nbsp; 服务排障记录 &nbsp; ×</b><span>＋</span></div><div class="editor-tools"><span>编辑</span><span class="run-label">预览</span><span>分屏</span><span>Markdown</span></div><div class="note-view"><p class="note-meta">工作日志 / 服务排障记录 &nbsp; · &nbsp; #运维</p><h3>把解决过程，留给下一次。</h3><p>检查服务状态后，记录关键查询与排查结果。<br>下次遇到同样的问题，从这里继续。</p><pre>SELECT name, status
FROM services
WHERE status = 'healthy';</pre><div class="note-check">☑ 确认数据库连接状态</div><div class="note-check">☑ 检查远端服务日志</div><div class="note-check">☐ 整理解决方案与后续步骤</div></div>`
  }
};

function selectWorkspace(name, focus = false) {
  const view = views[name];
  if (!view) return;
  document.querySelectorAll('[data-workspace]').forEach(tab => {
    const selected = tab.dataset.workspace === name;
    tab.setAttribute('aria-selected', String(selected));
    tab.tabIndex = selected ? 0 : -1;
    if (selected && focus) tab.focus();
  });
  document.querySelector('#workspace-panel').setAttribute('aria-labelledby', `tab-${name}`);
  document.querySelector('#demo-sidebar').innerHTML = view.sidebar;
  document.querySelector('#demo-content').innerHTML = view.content;
  document.querySelector('#window-context').textContent = view.context;
  document.querySelector('#demo-status').textContent = view.status;
}

const tabs = [...document.querySelectorAll('[data-workspace]')];
tabs.forEach((tab, index) => {
  tab.addEventListener('click', () => selectWorkspace(tab.dataset.workspace));
  tab.addEventListener('keydown', event => {
    let next;
    if (event.key === 'ArrowRight') next = (index + 1) % tabs.length;
    if (event.key === 'ArrowLeft') next = (index + tabs.length - 1) % tabs.length;
    if (event.key === 'Home') next = 0;
    if (event.key === 'End') next = tabs.length - 1;
    if (next !== undefined) {
      event.preventDefault();
      selectWorkspace(tabs[next].dataset.workspace, true);
    }
  });
});
selectWorkspace('sql');

const featured = [['MySQL', 'mysql'], ['PostgreSQL', 'postgres'], ['Redis', 'redis'], ['MongoDB', 'mongodb'], ['SQLite', 'sqlite'], ['DuckDB', 'duckdb'], ['ClickHouse', 'clickhouse'], ['Elasticsearch', 'elasticsearch']];
const featuredContainer = document.querySelector('#featured-databases');
featured.forEach(([name, icon]) => {
  const item = document.createElement('div');
  item.className = 'database-logo';
  const image = document.createElement('img');
  image.src = `./assets/databases/db-${icon}.svg`;
  image.alt = '';
  image.width = 35;
  image.height = 35;
  image.loading = 'lazy';
  const label = document.createElement('span');
  label.textContent = name;
  item.append(image, label);
  featuredContainer.append(item);
});

let category = 'all';
const search = document.querySelector('#database-search');
function renderDatabases() {
  const list = document.querySelector('#database-list');
  const matches = filterDatabases(search.value, category);
  list.replaceChildren();
  matches.forEach(({ name }) => {
    const chip = document.createElement('span');
    chip.className = 'database-chip';
    chip.textContent = name;
    list.append(chip);
  });
  if (!matches.length) {
    const message = document.createElement('p');
    message.className = 'empty-search';
    message.textContent = '没有找到匹配的数据源，请尝试其他名称或切换类别。';
    list.append(message);
  }
}
document.querySelectorAll('[data-filter]').forEach(button => {
  button.addEventListener('click', () => {
    category = button.dataset.filter;
    document.querySelectorAll('[data-filter]').forEach(item => {
      const selected = item === button;
      item.classList.toggle('active', selected);
      item.setAttribute('aria-pressed', String(selected));
    });
    renderDatabases();
  });
});
search.addEventListener('input', renderDatabases);
renderDatabases();

const menu = document.querySelector('.menu-toggle');
const navigation = document.querySelector('#navigation');
function closeMenu() {
  navigation.classList.remove('is-open');
  menu.setAttribute('aria-expanded', 'false');
  menu.setAttribute('aria-label', '展开导航');
}
menu.addEventListener('click', () => {
  const open = menu.getAttribute('aria-expanded') !== 'true';
  navigation.classList.toggle('is-open', open);
  menu.setAttribute('aria-expanded', String(open));
  menu.setAttribute('aria-label', open ? '收起导航' : '展开导航');
});
navigation.querySelectorAll('a').forEach(link => link.addEventListener('click', closeMenu));
document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && menu.getAttribute('aria-expanded') === 'true') {
    closeMenu();
    menu.focus();
  }
});

const dialog = document.querySelector('#community-dialog');
const copyStatus = document.querySelector('#copy-status');
document.querySelector('#community-open').addEventListener('click', () => {
  copyStatus.textContent = '';
  dialog.showModal();
});
document.querySelector('#community-close').addEventListener('click', () => dialog.close());
dialog.addEventListener('click', event => {
  const bounds = dialog.getBoundingClientRect();
  if (event.target === dialog && (event.clientX < bounds.left || event.clientX > bounds.right || event.clientY < bounds.top || event.clientY > bounds.bottom)) dialog.close();
});
document.querySelector('#copy-group').addEventListener('click', async () => {
  try {
    await navigator.clipboard.writeText('1135082583');
    copyStatus.textContent = '群号已复制，可以前往 QQ 搜索加入。';
  } catch {
    copyStatus.textContent = '请手动复制群号：1135082583';
  }
});
document.querySelector('#year').textContent = new Date().getFullYear();

// Fill the download buttons from the latest GitHub release; keep the releases page as fallback.
const downloadAssets = {
  'mac-arm64': /macos-arm64\.dmg$/i,
  'mac-x64': /macos-amd64\.dmg$/i,
  'win-x64': /windows-amd64-setup\.exe$/i,
  'win-arm64': /windows-arm64-setup\.exe$/i,
};
async function wireDownloads() {
  try {
    const response = await fetch('https://api.github.com/repos/ealink1/super-link/releases/latest', { headers: { Accept: 'application/vnd.github+json' } });
    if (!response.ok) return;
    const release = await response.json();
    const version = document.querySelector('#latest-version');
    if (version && release.tag_name) version.innerHTML = `最新版本：<a href="${release.html_url}" target="_blank" rel="noopener noreferrer">${release.tag_name}</a>`;
    document.querySelectorAll('[data-download]').forEach(button => {
      const pattern = downloadAssets[button.dataset.download];
      const asset = (release.assets || []).find(item => pattern.test(item.name));
      if (asset) button.href = asset.browser_download_url;
    });
  } catch {
    // Offline or rate-limited: keep links to the releases page.
  }
}
wireDownloads();
document.querySelectorAll('[data-copy]').forEach(button => {
  button.addEventListener('click', async () => {
    const text = button.dataset.copy;
    try {
      await navigator.clipboard.writeText(text);
      const old = button.textContent;
      button.textContent = '已复制';
      setTimeout(() => { button.textContent = old; }, 1600);
    } catch {
      button.textContent = '请手动复制';
    }
  });
});
