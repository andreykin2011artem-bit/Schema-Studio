'use strict';
const {connection:c,operation,apiVersion}=JSON.parse(require('node:fs').readFileSync(0,'utf8'));
async function read(){
  if(operation!=='introspect'||apiVersion!==1||!/^([a-zA-Z0-9_.-]+|\[[0-9a-fA-F:]+\])$/.test(c.host))throw Error();
  const {MongoClient}=require('mongodb');
  const client=new MongoClient('mongodb://'+c.host+':'+c.port,{
    ...(c.user?{auth:{username:c.user,password:c.password},authSource:c.authSource||'admin'}:{}),
    tls:c.tls,serverSelectionTimeoutMS:7000,connectTimeoutMS:6000,readPreference:'primaryPreferred'
  });
  try{
    await client.connect();
    const db=client.db(c.database);
    const entries=await db.listCollections({type:'collection'},{nameOnly:false}).toArray();
    const tables=[];
    for(const entry of entries){
      if(entry.name.startsWith('system.'))continue;
      const rules=entry.options?.validator?.$jsonSchema;
      const columns=new Map();
      function field(name,ty,required=false,comment=''){
        const prev=columns.get(name)||{name,pk:name==='_id',required:required||name==='_id',comment,types:new Set()};
        if(ty)prev.types.add(ty);
        columns.set(name,prev);
      }
      function walk(spec,prefix='',depth=0){
        if(depth>16)return;
        for(const [key,value] of Object.entries(spec.properties||{})){
          const name=prefix+key;
          const types=value.bsonType||value.type||'';
          for(const ty of [].concat(types))field(name,ty,spec.required?.includes(key),value.description||'');
          if(value.properties)walk(value,name+'.',depth+1);
        }
      }
      field('_id');
      if(rules)walk(rules);
      if(c.sampleLimit>0){
        // Only keys and BSON type names leave MongoDB, never the field values.
        const rows=await db.collection(entry.name).aggregate([
          {$limit:Math.min(50,c.sampleLimit)},
          {$project:{_id:0,fields:{$map:{input:{$objectToArray:'$$ROOT'},as:'f',in:{name:'$$f.k',type:{$type:'$$f.v'}}}}}},
          {$unwind:'$fields'},{$group:{_id:'$fields'}}
        ],{maxTimeMS:4500}).toArray();
        for(const row of rows)field(row._id.name,row._id.type);
      }
      const note=[rules?.description,c.sampleLimit?'Типы по первым 50 документам и валидатору.':rules?'Поля из $jsonSchema.':'Без валидатора. Для поиска полей включите выборку при подключении.'].filter(Boolean).join(' ');
      tables.push({schema:c.database,name:entry.name,comment:note,
        columns:[...columns.values()].map(({types,...v})=>({...v,ty:[...types].sort().join(' | ')||'unknown'}))});
    }
    tables.sort((a,b)=>a.name.localeCompare(b.name));
    return {tables,links:[]};
  }finally{await client.close();}
}
read().then(result=>process.stdout.write(JSON.stringify(result))).catch(e=>{
  const error=e.code==='MODULE_NOT_FOUND'?'driver':[13,18].includes(e.code)?'auth':
    /TLS|SSL|certificate/i.test(e.message)?'tls':e.name==='MongoServerSelectionError'?'network':'query';
  process.stdout.write(JSON.stringify({error}));
});
