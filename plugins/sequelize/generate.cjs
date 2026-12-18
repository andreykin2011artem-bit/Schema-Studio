// Schema Studio generator API v1. No npm dependencies for generation.
'use strict';
const fs = require('node:fs');
const input = JSON.parse(fs.readFileSync(0, 'utf8'));
if (input.apiVersion !== 1 || input.dialect !== 'postgresql') throw Error('Unsupported input');
const { tables, links } = input.schema;
const q = JSON.stringify;
const warnings = [];
const types = {
  smallint:'SMALLINT', integer:'INTEGER', bigint:'BIGINT', boolean:'BOOLEAN',
  uuid:'UUID', text:'TEXT', varchar:'TEXT', numeric:'DECIMAL', real:'REAL',
  'double precision':'DOUBLE', date:'DATEONLY', time:'TIME', timestamp:'DATE',
  timestamptz:'DATE', 'timestamp with time zone':'DATE', 'timestamp without time zone':'DATE',
  'time without time zone':'TIME', json:'JSON', jsonb:'JSONB', inet:'INET', bytea:'BLOB'
};
function dataType(ty, path) {
  const s = ty.toLowerCase().replace('character varying','varchar').replace(/,\s+/g, ',');
  if (Object.hasOwn(types,s)) return 'DataTypes.' + types[s];
  const size = /^varchar\((\d+)\)$/.exec(s);
  if (size) return 'DataTypes.STRING(' + Number(size[1]) + ')';
  const decimal = /^numeric\((\d+),(\d+)\)$/.exec(s);
  if (decimal) return 'DataTypes.DECIMAL(' + Number(decimal[1]) + ', ' + Number(decimal[2]) + ')';
  warnings.push(path + ': ' + ty + ' mapped to TEXT. Review the type.');
  return 'DataTypes.TEXT';
}
const hasV7 = tables.some(t => t.columns.some(c => !c.fk && ['V7','NativeV7'].includes(c.uuid_default)));
const out = ["'use strict';", "const { DataTypes, literal } = require('sequelize');"];
if (hasV7) out.push("const { v7: uuidv7 } = require('uuid'); // npm install uuid@11");
out.push('', 'module.exports = function defineModels(sequelize) {', '  const models = Object.create(null);');
const names = tables.map(t => t.schema + '.' + t.name);
if (new Set(names).size !== names.length) throw Error('Ambiguous qualified table names');
const groups = new Map();
for (const l of links) {
  const k = q([l.from, l.to, l.name]);
  if (!groups.has(k)) groups.set(k, []);
  groups.get(k).push(l);
}
const simple = [];
for (const group of groups.values()) {
  if (group.length === 1) simple.push(group[0]);
  else warnings.push(group[0].name + ': composite foreign key retained as scalar columns.');
}
tables.forEach((t,i) => {
  const id = q(names[i]);
  out.push('','  models[' + id + '] = sequelize.define(' + id + ', {');
  t.columns.forEach((c,j) => {
    const props = ['type: ' + dataType(c.ty, names[i] + '.' + c.name),
      'allowNull: ' + !(c.required || c.pk)];
    if (c.pk) props.push('primaryKey: true');
    if (c.identity) props.push('autoIncrement: true');
    if (c.comment) props.push('comment: ' + q(c.comment));
    if (!c.fk && c.ty.toLowerCase() === 'uuid') {
      const defs = { V4: 'DataTypes.UUIDV4', V7:'uuidv7', NativeV7:'uuidv7',
        DbV4:"literal('pg_catalog.gen_random_uuid()')", DbV7:"literal('pg_catalog.uuidv7()')" };
      if (Object.hasOwn(defs,c.uuid_default)) props.push('defaultValue: ' + defs[c.uuid_default]);
    }
    const link = simple.find(l => l.from === i && l.col === j);
    if (link) {
      const target = tables[link.to];
      props.push('references: ' + q({model:{schema:target.schema, tableName:target.name},key:target.columns[link.target].name}));
    }
    out.push('    [' + q(c.name) + ']: { ' + props.join(', ') + ' },');
  });
  const options = {schema:t.schema, tableName:t.name, timestamps:false, freezeTableName:true};
  if (t.comment) options.comment = t.comment;
  out.push('  }, ' + q(options) + ');');
  if (!t.columns.some(c=>c.pk)) {
    if (t.columns.some(c => c.name === 'id')) throw Error(names[i] + ': Sequelize requires an explicit primary key for id');
    out.push('  models[' + id + "].removeAttribute('id');");
    warnings.push(names[i] + ': no primary key. Avoid instance mutations.');
  }
});
out.push('');
simple.forEach((l,n) => {
  const col = tables[l.from].columns[l.col].name;
  let alias = 'ref_' + n + '_' + col;
  while (tables[l.from].columns.some(c=>c.name===alias)) alias += '_';
  const options = { as:alias, foreignKey:col, targetKey:tables[l.to].columns[l.target].name, constraints:false };
  out.push('  models[' + q(names[l.from]) + '].belongsTo(models[' + q(names[l.to]) + '], ' + q(options) + ');');
});
out.push('  return models;', '};', '');
process.stdout.write(q({files:[{name:'models.cjs', content:out.join('\n')}], warnings}));
