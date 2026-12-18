// Minimal multi-file generator. No npm dependencies.
const input = JSON.parse(require('node:fs').readFileSync(0,'utf8'));
if (input.apiVersion !== 1 || input.operation !== 'generate') throw Error('Unsupported protocol');
function typeOf(ty) {
  if (/^(bool|boolean)$/i.test(ty)) return 'boolean';
  if (/^(smallint|integer|int|double|float|real)(\(\d+\))?$/i.test(ty)) return 'number';
  if (/^(text|uuid|string|varchar|char|character varying)(\(\d+\))?$/i.test(ty)) return 'string';
  return 'unknown';
}
const files = input.schema.tables.map((table,i) => {
  const name = 'Row' + (i+1) + '_' + table.name.replace(/[^a-zA-Z0-9_]/g, '_').slice(0,64);
  const fields = table.columns.map(c =>
    '  ' + JSON.stringify(c.name) + ': ' + typeOf(c.ty) + (c.required || c.pk ? '' : ' | null') + ';'
  );
  return {name:name+'.ts', content:'export interface '+name+' {\n'+fields.join('\n')+'\n}\n'};
});
process.stdout.write(JSON.stringify({files}));
