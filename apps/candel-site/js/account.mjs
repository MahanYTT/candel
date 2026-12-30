/* Candel - Copyright (C) 2026 MahanYTT. Local node account UI. No token, email or password is persisted here. */
const actions=new Set(['register','verify','resend','login','session','logout','recovery/request','recovery/confirm']);
const join=(id,fn)=>document.getElementById(id)?.addEventListener('click',fn);
const msg=(id,s)=>{const e=document.getElementById(id);if(e)e.textContent=s;};
export async function accountCall(action,body,fetcher=globalThis.fetch){
  if(!actions.has(action))throw Error('Unsupported account action.');
  const ac=new AbortController(),timer=setTimeout(()=>ac.abort(),10000);
  try{
    const method=action==='session'?'GET':'POST',h={Accept:'application/json','X-Candel-Session':'cookie'};
    if(body)h['Content-Type']='application/json';
    const r=await fetcher('/api/v1/auth/'+action,{method,headers:h,body:body?JSON.stringify(body):undefined,credentials:'same-origin',mode:'same-origin',cache:'no-store',redirect:'error',referrerPolicy:'same-origin',signal:ac.signal});
    if(!r.ok){const messages={400:'Check the entered details. The node rejected this request.',401:action==='session'?'No current verified session.':'The credentials or code were not accepted.',403:'The local node did not permit this account request.',409:'The account request conflicts with existing state.',429:'The node is limiting requests. Wait before retrying.',503:'Account storage or email delivery is unavailable on this node.'};
      const e=new Error(messages[r.status]||'The node could not complete this account request.');e.status=r.status;throw e;}
    if(action==='recovery/request'&&r.status!==202)throw Error('The local node did not accept the recovery request.');
    if(action==='recovery/confirm'&&r.status!==204)throw Error('The local node did not confirm the credential change.');
    if(r.status===204)return null;
    if(!r.headers.get('content-type')?.includes('application/json'))throw Error('This is not a compatible Candel account service.');
    const data=await r.json();if(!data||typeof data!=='object'||data.session_token)throw Error('The node did not return a cookie-only session.');return data;
  }finally{clearTimeout(timer);}
}
export function attachAccount({onSession=()=>{}}={}){
  const panel=document.getElementById('account-panel');
  if(!panel||document.documentElement.dataset.candelTarget!=='node')return;
  panel.hidden=false;if(!window.isSecureContext){msg('account-state','Use an HTTPS or loopback connection before signing in.');return;}
  const $=id=>document.getElementById(id),form=$('account-form'),mode=$('auth-mode');let status='unknown',currentOwner=null,busy=false,last=0,epoch=0;
  const note=s=>msg('account-state',s);
  function paint(){
    const signed=status==='signed',offline=status==='offline';onSession(signed&&!busy?currentOwner:null);
    $('account-editor').hidden=signed;$('account-signout').hidden=!signed;
    for(const node of panel.querySelectorAll('button,input,select'))node.disabled=busy||offline;
    $('account-check').disabled=busy;
    $('auth-password-wrap').hidden=!['login','register','recovery/confirm'].includes(mode.value);$('auth-password').required=['login','register','recovery/confirm'].includes(mode.value);$('auth-password').autocomplete=mode.value==='login'?'current-password':'new-password';
    $('auth-name-wrap').hidden=mode.value!=='register';const code=['verify','recovery/confirm'].includes(mode.value);$('auth-code-wrap').hidden=!code;$('auth-code').required=code;
    $('auth-code').pattern=mode.value==='recovery/confirm'?'[0-9]{8}':'[0-9]{6}';$('auth-code').maxLength=mode.value==='recovery/confirm'?8:6;
    $('auth-code-label').textContent=mode.value==='recovery/confirm'?'Eight-digit password reset code':'Six-digit email verification code';$('auth-password-label').textContent=mode.value==='recovery/confirm'?'New password':'Password';
    const txt={login:'Sign in on this node',register:'Register and email a code',verify:'Verify code',resend:'Email a new code','recovery/request':'Request a reset code','recovery/confirm':'Reset password and sign out other sessions'}[mode.value];msg('account-do',txt);
  }
  async function check(quiet=false){
    if(busy)return;const id=++epoch;busy=true;paint();
    try{const j=await accountCall('session');if(id!==epoch)return;
      if(j?.profile?.email_verified!==true||typeof j.profile.id!=='string'||!Number.isSafeInteger(j.expires_at_ms)||j.expires_at_ms<=Date.now()){status='unknown';note('The node did not confirm an unexpired session.');}
      else{status='signed';currentOwner=j.profile.id;const n=typeof j.profile.display_name==='string'&&j.profile.display_name.trim()?j.profile.display_name:'your account';note('Signed in on this node as '+n+'. Session checked '+new Date().toISOString().slice(11,19)+' UTC.');}
    }catch(e){if(id!==epoch)return;if(e.status===401){status='out';note('No active account session on this node.');}else{status='offline';note('Cannot verify your account on this node. Account actions are unavailable.');}}
    finally{if(id===epoch){busy=false;last=Date.now();paint();}}
  }
  async function submit(action,body){
    if(busy||status==='offline')return;const id=++epoch;busy=true;note('Waiting for this node…');paint();
    try{const j=await accountCall(action,body);if(id!==epoch)return;
      if(action==='register'||action==='resend'){if(j?.mailcow_sent!==true)throw Error('The node did not confirm that an email was sent.');mode.value='verify';note('The node accepted the verification email. Enter the code you receive; delivery is not guaranteed.');}
      else if(action==='recovery/request'){
        if(j?.accepted!==true)throw Error('Recovery request was not accepted.');
        mode.value='recovery/confirm';note('If this email belongs to a verified account on this node, use its eight-digit recovery code. A code is not proof of delivery.');}
      else if(action==='recovery/confirm'){if(j!==null)throw Error('Password reset not confirmed.');status='out';mode.value='login';note('Password changed. Previous sessions were revoked. Sign in with the new password.');}
      else if(action==='logout'){status='out';note('Signed out of this node.');}
      else{status='unknown';busy=false;await check();}
    }catch(e){if(id!==epoch)return;note(e.status?e.message:'The node could not confirm this account change. Check the connection and session before retrying.');}
    finally{if(body){delete body.password;delete body.new_password;delete body.code;}if(id===epoch){busy=false;paint();}}
  }
  form.addEventListener('submit',e=>{e.preventDefault();if(!form.reportValidity()||busy)return;const action=mode.value,body={email:$('auth-email').value.trim()};
    if(action==='login'||action==='register'){body.password=$('auth-password').value;$('auth-password').value='';}
    if(action==='recovery/confirm'){body.new_password=$('auth-password').value;$('auth-password').value='';}
    if(action==='register')body.display_name=$('auth-name').value.trim();if(action==='verify'||action==='recovery/confirm'){body.code=$('auth-code').value.trim();$('auth-code').value='';}
    submit(action,body);
  });mode.addEventListener('change',()=>{$('auth-password').value='';$('auth-code').value='';paint();});
  join('account-signout',()=>submit('logout',{}));join('account-check',()=>check());panel.addEventListener('toggle',()=>{if(panel.open&&Date.now()-last>60000)check();});
  window.addEventListener('offline',()=>{epoch++;busy=false;status='offline';note('Offline. No account session can be verified.');paint();});
  window.addEventListener('online',()=>{if(panel.open)check();});document.addEventListener('visibilitychange',()=>{if(!document.hidden&&panel.open&&Date.now()-last>60000)check(true);});
  $('account-form').hidden=false;paint();
}
