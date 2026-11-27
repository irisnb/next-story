import test from 'node:test';
import assert from 'node:assert/strict';
import {createServer} from 'node:http';
import {spawn} from 'node:child_process';
import {mkdtempSync,rmSync,readdirSync,statSync,readFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {createInterface} from 'node:readline';
import {once} from 'node:events';
import {setTimeout as wait} from 'node:timers/promises';

test('card trials send only the supplied turn, expose no tools and accept cancellation', async () => {
  const bodies=[];
  const server=createServer(async(req,res)=>{
    let raw=''; for await (const chunk of req) raw+=chunk;
    bodies.push(JSON.parse(raw));
    if(bodies.length===2)return; // Hold the response until the driver receives cancel_message.
    const frame=(delta,finish_reason)=>`data: ${JSON.stringify({id:'synthetic',object:'chat.completion.chunk',model:'local',choices:[{index:0,delta,finish_reason}]})}\n\n`;
    res.writeHead(200,{'content-type':'text/event-stream'});
    res.end(frame({role:'assistant',content:'FIRST_ANSWER'},null)+frame({},'stop')+'data: [DONE]\n\n');
  });
  await new Promise(ok=>server.listen(0,'127.0.0.1',ok));
  const home=mkdtempSync(join(tmpdir(),'card-trial-'));
  const child=spawn(process.execPath,[fileURLToPath(new URL('../driver.mjs',import.meta.url)),'--api-base',`http://127.0.0.1:${server.address().port}`,'--model','local'],{stdio:['pipe','pipe','ignore'],env:{...process.env,DSH_HOME:home,DEEPSEEK_API_KEY:'synthetic'}});
  const exited=once(child,'exit');
  const inbox=[];
  createInterface({input:child.stdout}).on('line',line=>inbox.push(JSON.parse(line)));
  const send=cmd=>child.stdin.write(JSON.stringify(cmd)+'\n');
  async function until(fn){for(let i=0;i<500;i++){if(fn())return;await wait(20)}assert.fail('driver timed out')}
  try{
    await until(()=>inbox.some(e=>e.type==='ready'));
    for(const i of [1,2]){
      const session_id=`trial-card-${i}`,message_id=`m${i}`;
      send({type:'start_session',session_id,session_kind:'trial',system_prompt:'IDENTITY\nRULES'});
      await until(()=>inbox.some(e=>e.session_id===session_id&&e.type==='session_started'));
      send({type:'send_message',session_id,message_id,text:`FOCUS_${i}`,chain_cards:`CARD_${i}`});
      await until(()=>bodies.length===i);
      const body=bodies[i-1];assert.deepEqual(body.tools??[],[]);
      assert.equal(body.messages.length,2);
      assert.ok(body.messages[0].content.includes(`CARD_${i}`));
      assert.equal(body.messages[1].content,`FOCUS_${i}`);
      if(i===2){assert.doesNotMatch(JSON.stringify(body),/FIRST_ANSWER|FOCUS_1|CARD_1/);send({type:'cancel_message',session_id,message_id})}
      await until(()=>inbox.some(e=>e.session_id===session_id&&(i===1?e.type==='message_done':e.type==='message_failed'&&e.code==='cancelled')));
      send({type:'end_session',session_id});
      await until(()=>inbox.some(e=>e.type==='session_ended'&&e.session_id===session_id));
    }
    for(const name of readdirSync(home,{recursive:true})){const file=join(home,name);if(statSync(file).isFile())assert.equal(readFileSync(file).includes('FOCUS_1'),false,'trial material persisted in driver home')}
  }finally{child.kill();await exited;server.closeAllConnections();server.close();rmSync(home,{recursive:true,force:true})}
});
