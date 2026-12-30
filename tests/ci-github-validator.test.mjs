import test from "node:test";
import assert from "node:assert/strict";
import { validateRun } from "./ci-github-validator.mjs";
const policy={repository:"provoware/PROVOWARE_DATEIFINDER",repositoryId:1,workflowId:2,runId:3,attempt:1,revision:"a".repeat(40),requiredJobs:["Rust","Frontend"]};
const run={id:3,run_attempt:1,workflow_id:2,repository:{id:1},head_repository:{id:1},head_sha:policy.revision,head_branch:"main",event:"push",status:"completed",conclusion:"success"};
const job={id:4,name:"Rust",run_id:3,run_attempt:1,head_sha:policy.revision,status:"completed",conclusion:"success"};
const jobs=[job,{...job,id:5,name:"Frontend"}];
const invoke=(r=run,j={total_count:2,jobs},p=policy)=>validateRun(p,"fixture-token",async(url,options)=>{
  assert.equal(options.headers.Authorization,"Bearer fixture-token");
  assert.equal(options.redirect,"error");
  return {ok:true,json:async()=>structuredClone(url.includes("/jobs?")?j:r)};
});
const denied=async promise=>{const x=await promise;assert.equal(x.verified,false);assert.equal(x.reusable,false);assert.equal(x.action,"run");};
test("valid API fixture remains shadow only",async()=>{const x=await invoke();assert.equal(x.verified,true);assert.equal(x.reusable,false);assert.equal(x.action,"run");});
for(const [key,value] of Object.entries({id:9,run_attempt:2,workflow_id:9,repository:{id:9},head_repository:{id:9},head_sha:"b".repeat(40),head_branch:"feature",event:"pull_request",status:"in_progress",conclusion:"failure"})){
 test("run mismatch "+key,()=>denied(invoke({...run,[key]:value})));
}
for(const [key,value] of Object.entries({run_id:9,run_attempt:2,head_sha:"b".repeat(40),status:"queued",conclusion:"skipped"})){
 test("job mismatch "+key,()=>denied(invoke(run,{total_count:2,jobs:[{...job,[key]:value},jobs[1]]})));
}
for(const [name,data] of Object.entries({missing:{total_count:1,jobs:[job]},duplicateId:{total_count:2,jobs:[job,{...jobs[1],id:4}]},duplicateName:{total_count:2,jobs:[job,{...jobs[1],name:"Rust"}]},truncated:{total_count:3,jobs},empty:{total_count:2,jobs:[]},malformed:{total_count:2,jobs:null}})){
 test(name,()=>denied(invoke(run,data)));
}
test("API forbidden",()=>denied(validateRun(policy,"fixture-token",async()=>({ok:false}))));
test("network failure",()=>denied(validateRun(policy,"fixture-token",async()=>{throw Error("offline");})));
test("invalid policy",()=>denied(invoke(run,undefined,{...policy,requiredJobs:[]})));
test("pagination changes total",()=>{let page=0;return denied(validateRun(policy,"fixture-token",async url=>({ok:true,json:async()=>url.includes("/jobs?")?{total_count:++page===1?2:3,jobs:[job]}:run})));});
