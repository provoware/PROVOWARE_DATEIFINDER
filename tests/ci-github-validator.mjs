// Shadow-only API validator. Invoke exclusively from a protected consumer.
// Expected policy must originate outside the candidate checkout.
export async function validateRun(expected, token, request = fetch) {
  const deny = reason => ({ verified: false, reusable: false, action: "run", reason });
  try {
    const {repository, repositoryId, workflowId, runId, attempt, revision, requiredJobs} = expected;
    if (!/^[\w.-]+\/[\w.-]+$/.test(repository) || !/^[a-f0-9]{40}$/.test(revision) ||
        ![repositoryId,workflowId,runId,attempt].every(n=>Number.isSafeInteger(n)&&n>0) ||
        !Array.isArray(requiredJobs)||!requiredJobs.length||requiredJobs.some(n=>typeof n!=="string"||!n.trim())||
        new Set(requiredJobs).size!==requiredJobs.length||typeof token!=="string"||!token.trim()) return deny("invalid policy");
    const get = async path => {
      const response = await request("https://api.github.com/repos/"+repository+path,{
        headers:{Authorization:"Bearer "+token,Accept:"application/vnd.github+json","X-GitHub-Api-Version":"2022-11-28"},
        redirect:"error",signal:AbortSignal.timeout(15000)
      });
      if (!response.ok) throw new Error("API failure");
      return response.json();
    };
    const path="/actions/runs/"+runId;
    const run=await get(path+"/attempts/"+attempt);
    if(run.id!==runId||run.run_attempt!==attempt||run.workflow_id!==workflowId||
       run.repository?.id!==repositoryId||run.head_repository?.id!==repositoryId||
       run.head_sha!==revision||run.head_branch!=="main"||run.event!=="push"||
       run.status!=="completed"||run.conclusion!=="success") return deny("run mismatch");
    const jobs=[];
    let total;
    for(let page=1;page<=20;page++){
      const data=await get(path+"/attempts/"+attempt+"/jobs?per_page=100&page="+page);
      if(!Number.isSafeInteger(data.total_count)||data.total_count<1||!Array.isArray(data.jobs)||data.jobs.length>100) return deny("invalid job response");
      if(total===undefined) total=data.total_count;
      if(total!==data.total_count) return deny("unstable pagination");
      jobs.push(...data.jobs);
      if(jobs.length===total) break;
      if(!data.jobs.length||jobs.length>total) return deny("incomplete jobs");
    }
    if(jobs.length!==total||new Set(jobs.map(j=>j.id)).size!==jobs.length||new Set(jobs.map(j=>j.name)).size!==jobs.length) return deny("ambiguous jobs");
    for(const name of requiredJobs){
      const job=jobs.find(j=>j.name===name);
      if(!job||job.run_id!==runId||job.run_attempt!==attempt||job.head_sha!==revision||job.status!=="completed"||job.conclusion!=="success") return deny("required job not successful");
    }
    return {verified:true,reusable:false,action:"run",reason:"shadow mode; protected workflow provenance not yet established"};
  } catch {return deny("API or validation error");}
}
