'use strict';
const {connection:c,operation,apiVersion} = JSON.parse(require('node:fs').readFileSync(0,'utf8'));
async function read(){
  if(operation!=='introspect'||apiVersion!==1) throw Error();
  const db=await require('mysql2/promise').createConnection({
    host:c.host, port:c.port, user:c.user,password:c.password,database:c.database,
    ssl:c.tls ? {rejectUnauthorized:true,verifyIdentity:true} : undefined,
    connectTimeout:7000, multipleStatements:false
  });
  try {
    const [rows]=await db.execute(`
      SELECT c.TABLE_NAME AS tbl,c.COLUMN_NAME AS col,c.COLUMN_TYPE AS ty,
        c.IS_NULLABLE AS nullable,c.COLUMN_KEY AS key_type,c.EXTRA AS extra,
        c.COLUMN_COMMENT AS note,t.TABLE_COMMENT AS description
      FROM information_schema.COLUMNS c
      JOIN information_schema.TABLES t ON t.TABLE_SCHEMA=c.TABLE_SCHEMA AND t.TABLE_NAME=c.TABLE_NAME
      WHERE c.TABLE_SCHEMA=? AND t.TABLE_TYPE='BASE TABLE'
      ORDER BY c.TABLE_NAME,c.ORDINAL_POSITION`,[c.database]);
    const tables=[],links=[],ids=new Map();
    for(const r of rows){
      if(!ids.has(r.tbl)){
        ids.set(r.tbl,tables.length);
        tables.push({schema:c.database,name:r.tbl,comment:r.description||'',columns:[]});
      }
      tables[ids.get(r.tbl)].columns.push({name:r.col,ty:r.ty,required:r.nullable==='NO',
        pk:r.key_type==='PRI',identity:r.extra.includes('auto_increment'),comment:r.note||''});
    }
    const [keys]=await db.execute(`
      SELECT TABLE_NAME AS tbl,COLUMN_NAME AS col,REFERENCED_TABLE_NAME AS dest,
        REFERENCED_COLUMN_NAME AS target,CONSTRAINT_NAME AS fk
      FROM information_schema.KEY_COLUMN_USAGE
      WHERE TABLE_SCHEMA=? AND REFERENCED_TABLE_SCHEMA=?
      ORDER BY TABLE_NAME,CONSTRAINT_NAME,ORDINAL_POSITION`,[c.database,c.database]);
    for(const k of keys){
      const from=ids.get(k.tbl),to=ids.get(k.dest);
      if(from===undefined||to===undefined)continue;
      const col=tables[from].columns.findIndex(f=>f.name===k.col);
      const target=tables[to].columns.findIndex(f=>f.name===k.target);
      if(col>=0&&target>=0)links.push({from,col,to,target,name:k.fk});
    }
    return {tables,links};
  }finally{await db.end();}
}
read().then(result=>process.stdout.write(JSON.stringify(result))).catch(e=>{
  const code=String(e.code);
  const error=code==='MODULE_NOT_FOUND'?'driver':code==='PUBLIC_KEY_RETRIEVAL_NOT_ALLOWED'?'tls':/DENIED|ACCESS|AUTH/.test(code)?'auth':
    /SSL|TLS|CERT/.test(code)?'tls':/ECONN|TIMEOUT|TIMEDOUT|NOTFOUND/.test(code)?'network':'query';
  process.stdout.write(JSON.stringify({error}));
});
