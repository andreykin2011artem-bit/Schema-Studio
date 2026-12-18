const request = JSON.parse(require("node:fs").readFileSync(0, "utf8"));
if (request.operation !== "migrate" || request.apiVersion !== 1) {
  throw new Error("Expected migration API v1");
}
const sql = request.statements.join("\n");
const fence = "`".repeat(Math.max(3, ...(sql.match(/`+/g) || []).map(s => s.length + 1)));
const content = [
  "# PostgreSQL", "",
  `Таблиц до изменений — ${request.before.tables.length}, в целевой схеме — ${request.after.tables.length}.`,
  `Выбрано SQL-команд — ${request.statements.length}.`, "",
  fence + "sql", sql, fence, ""
].join("\n");
process.stdout.write(JSON.stringify({ files: [{name: "migration.md", content}] }));
