const sql = ['MySQL', 'MariaDB', 'GoldenDB', 'DiRoS', 'StarRocks', 'Sphinx', 'OceanBase', 'PostgreSQL', 'Kingbase', 'Vastbase', 'openGauss', 'GaussDB', 'HighGo', 'Oracle', 'SQL Server', 'SQLite', 'DuckDB', '达梦', 'IRIS', 'Caché', 'ClickHouse', 'Trino'];
const other = ['TDengine', 'IoTDB', 'Redis', 'MongoDB', 'Elasticsearch', 'Qdrant', 'Chroma', 'Milvus', 'Kafka', 'MQTT', 'RabbitMQ', 'Pulsar', 'RocketMQ', 'Nacos', '自定义连接'];
export const databases = [...sql.map(name => ({ name, category: 'sql' })), ...other.map(name => ({ name, category: 'other' }))];
const aliases = { '达梦': 'dameng dm', '自定义连接': 'custom', 'PostgreSQL': 'postgres pg', 'SQL Server': 'mssql', 'OceanBase': 'oceanbase mysql oracle', 'Caché': 'cache' };
export function filterDatabases(query = '', category = 'all') {
  const needle = query.trim().toLocaleLowerCase();
  return databases.filter(item => (category === 'all' || item.category === category) && `${item.name} ${aliases[item.name] || ''}`.toLocaleLowerCase().includes(needle));
}
