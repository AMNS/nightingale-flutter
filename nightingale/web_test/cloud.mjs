// web/cloud.js against stand-ins for Dropbox and Google Drive: node web_test/cloud.mjs web/cloud.js
import fs from 'fs'; import assert from 'assert/strict'; import {createHash} from 'crypto';
const store=new Map(); globalThis.localStorage={getItem:k=>store.get(k)??null,setItem:(k,v)=>store.set(k,v),removeItem:k=>store.delete(k)};
globalThis.document={baseURI:'https://ngale.app/next/',head:{append(s){queueMicrotask(()=>s.onload())}},createElement:()=>({})};
let popup; globalThis.open=()=>popup={};
globalThis.nightingaleCloudKeys={dropbox:'KEY',google:{client:'C',key:'K',project:'1'}};
const log=[]; let rev=1, valid='t1', challenge, denied=false;
const db=new Map([['/Für Elise.ngl',{id:'id:1',rev:'r1',data:[1,2]}],['/notes.txt',{id:'id:2',rev:'r1',data:[]}]]);
const meta=(p,f)=>({'.tag':'file',id:f.id,path_display:p,path_lower:p.toLowerCase(),rev:f.rev,client_modified:'2027-01-01T00:00:00Z'});
const J=(o,s=200,h={})=>new Response(JSON.stringify(o),{status:s,headers:h});
const drive=new Map([['g1',{id:'g1',name:'a.ngl',modifiedTime:'2027-01-01T00:00:00Z',headRevisionId:'1',data:[7]}]]);
globalThis.fetch=async(u,o={})=>{u=new URL(u);log.push(u.pathname);const auth=o.headers?.Authorization;
 if(u.pathname==='/oauth2/token'){const b=o.body;assert.equal(b.get('client_id'),'KEY');
  if(b.get('grant_type')==='authorization_code'){assert.equal(b.get('redirect_uri'),'https://ngale.app/next/signed-in.html');assert.equal(createHash('sha256').update(b.get('code_verifier')).digest('base64url'),challenge);return J({access_token:valid,expires_in:14400,refresh_token:'R'})}
  return denied?J({error:'invalid_grant'},400):J({access_token:valid,expires_in:14400})}
 if(u.host.includes('dropboxapi')){ if(auth!==`Bearer ${valid}`)return J({error_summary:'expired_access_token/'},401);
  const arg=o.headers['Dropbox-API-Arg']; if(arg)assert.match(arg,/^[\x20-\x7e]*$/); const a=arg&&JSON.parse(arg);
  if(u.pathname.endsWith('list_folder'))return J({entries:[[...db].map(([p,f])=>meta(p,f))[0]],has_more:true,cursor:'c'});
  if(u.pathname.endsWith('continue'))return J({entries:[...db].map(([p,f])=>meta(p,f)).slice(1),has_more:false});
  if(u.pathname.endsWith('download')){const[p,f]=[...db].find(([,f])=>f.id===a.path);return new Response(new Uint8Array(f.data),{headers:{'dropbox-api-result':JSON.stringify(meta(p,f)).replace('ü','\\u00fc')}})}
  if(u.pathname.endsWith('upload')){let p=a.path;const old=db.get(p);if(a.mode==='add'?old:old?.rev!==a.mode.update)p=p.replace('.ngl',' (conflicted copy).ngl');const f={id:db.get(p)?.id??'id:'+Math.random(),rev:'r'+(++rev),data:[...o.body]};db.set(p,f);return J(meta(p,f))}
  return J({})}
 if(auth!=='Bearer g')return J({error:{message:'no'}},401);
 const id=u.pathname.split('/').pop();
 if(o.method==='PATCH'){const f=drive.get(id);f.data=[...o.body];f.headRevisionId+='x';return J(f)}
 if(o.method==='POST'){const t=await o.body.text();const name=JSON.parse(t.match(/\{.*\}/)[0]).name;const f={id:'n'+drive.size,name,modifiedTime:'2027-01-02T00:00:00Z',headRevisionId:'1'};drive.set(f.id,f);return J(f)}
 if(id==='files')return J({files:[...drive.values()]});
 const f=drive.get(id);return u.searchParams.has('alt')?new Response(new Uint8Array(f.data)):J(f)};
globalThis.google={accounts:{oauth2:{initTokenClient:c=>({requestAccessToken:()=>queueMicrotask(()=>c.callback({access_token:'g',expires_in:3600}))}),hasGrantedAllScopes:()=>true,revoke(){}}}};
(0,eval)(fs.readFileSync(process.argv[2],'utf8')); let c=nightingaleCloud;
const tick=()=>new Promise(d=>setTimeout(d,20));
const back=async q=>{for(let i=0;!popup.location&&i<50;i++)await tick();const u=new URL(popup.location);challenge=u.searchParams.get('code_challenge');assert.equal(u.searchParams.get('token_access_type'),'offline');const b=new BroadcastChannel('nightingale-signed-in');b.postMessage('?state=wrong&code=x');b.postMessage(`?state=${u.searchParams.get('state')}&${q}`);await tick();b.close()};
assert.deepEqual(c.names(),['dropbox','google']);assert.equal(c.isSignedIn('dropbox'),false);await assert.rejects(c.list('dropbox'),/sign in again/);
let s=c.signIn('dropbox');await back('error=access_denied');assert.equal(await s,false);
s=c.signIn('dropbox');await tick();c.cancel('dropbox');assert.equal(await s,false);
s=c.signIn('dropbox');await back('code=x');assert.equal(await s,true);assert.equal(c.isSignedIn('dropbox'),true);
let l=await c.list('dropbox');assert.deepEqual(l.map(f=>f.name),['Für Elise.ngl']);
let o=await c.open('dropbox',l[0]);assert.deepEqual([...o.data],[1,2]);assert.match(o.path,/Für Elise\.ngl$/);
valid='t2';assert.equal(await c.write(o.path,new Uint8Array([3])),null);assert.deepEqual(db.get('/Für Elise.ngl').data,[3]);
assert.equal(await c.write(o.path,new Uint8Array([4])),null);
db.get('/Für Elise.ngl').rev='else';assert.equal(await c.write(o.path,new Uint8Array([5])),'Für Elise (conflicted copy).ngl');assert.deepEqual(db.get('/Für Elise.ngl').data,[4]);
assert.equal(await c.write(o.path,new Uint8Array([6])),null);assert.deepEqual(db.get('/Für Elise (conflicted copy).ngl').data,[6]);
let p=c.place('dropbox','New.ngl');assert.equal(c.has(p),true);assert.equal(c.has('/x'),false);assert.equal(await c.write(p,new Uint8Array([9])),null);assert.deepEqual(db.get('/New.ngl').data,[9]);
denied=true;valid='t3';await assert.rejects(c.list('dropbox'),/sign in again/);assert.equal(c.isSignedIn('dropbox'),false);assert.equal(store.size,0);
assert.equal(await c.signIn('google'),true);l=await c.list('google');assert.equal(l[0].name,'a.ngl');o=await c.open('google',l[0]);assert.deepEqual([...o.data],[7]);
assert.equal(await c.write(o.path,new Uint8Array([8])),null);assert.deepEqual(drive.get('g1').data,[8]);assert.equal(await c.write(o.path,new Uint8Array([8])),null);
drive.get('g1').headRevisionId='else';assert.equal(await c.write(o.path,new Uint8Array([1])),'a (conflicted copy).ngl');assert.deepEqual(drive.get('g1').data,[8]);
p=c.place('google','b.ngl');assert.equal(await c.write(p,new Uint8Array([2])),null);assert.equal((await c.list('google')).length,3);
console.log('all fine');process.exit();
