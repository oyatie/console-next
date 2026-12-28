// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { createServer } from "vite";
import { loadCatalog, t } from "@console/i18n";
import { browserTestOptimizeDeps, chromium } from "../lib/browser-test";

/** The lock and the sign-in screens in a real browser, over a screen with a sheet where a test asks for one. */
export async function serveReAuth(name: string) {
  await loadCatalog("ko");
  const server = await createServer({ configFile: false, cacheDir: `.cache/${name}`, logLevel: "error", optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{ name: "reauth-test", resolveId: id => id === "/reauth-test.js" ? "\0reauth-test" : undefined,
      load: id => id === "\0reauth-test" ? `
        import {createElement as h,useState} from 'react'; import {createRoot} from 'react-dom/client';
        import {configure,session} from '@console/api'; import {loadCatalog} from '@console/i18n';
        import {registerDraft} from '/apps/web/src/lib/react/draft-owner.ts';
        import {useRoutePresentation} from '/apps/web/src/lib/react/announce.ts';
        import {consentDestination} from '/apps/web/src/lib/react/session.ts';
        import {IdleGuard} from '/apps/web/src/auth/IdleGuard.tsx';
        import {watchSession} from '/apps/web/src/auth/idle.ts';
        import {emptyDocument} from '/apps/web/src/auth/taken-over.tsx';
        import '/apps/web/src/app.css';
        import {QueryClient,QueryClientProvider} from '@tanstack/react-query';
        import {createMemoryHistory,createRootRoute,createRoute,createRouter,RouterProvider} from '@tanstack/react-router';
        import {Login} from '/apps/web/src/auth/Login.tsx';
        import {SetupPasskey} from '/apps/web/src/auth/SetupPasskey.tsx';
        configure({baseUrl:location.origin,refresh:{kind:'cookie'},passkeys:{get:async()=>null,create:async()=>null,autofill:async()=>false}});
        await loadCatalog('ko');
        const client=new QueryClient({defaultOptions:{queries:{retry:false}}});
        const root=createRoot(document.getElementById('root'));
        if(location.search.includes('watch')) watchSession(client,()=>undefined,elsewhere=>emptyDocument(root,elsewhere));
        session.set({access_token:'h.'+btoa(JSON.stringify({sub:'user',org:'tenant'}))+'.s',requires_passkey_setup:false});
        const search=new URLSearchParams(location.search);
        if(search.has('draft')) registerDraft('draft',{principal:session.principal,text:()=>'half a report'});
        if (!search.has('view') && !search.has('screen')) session.expire(search.get('reason'));
        window.end=reason=>session.expire(reason);
        window.signInAgain=(sub='user')=>session.set({access_token:'h.'+btoa(JSON.stringify({sub,org:'tenant'}))+'.s',requires_passkey_setup:false});
        function Recovery() {
          const [signingIn,setSigningIn]=useState(false);
          window.returnToDraft=()=>setSigningIn(false);
          return h(IdleGuard,{signingIn,onCodeSignIn:()=>{window.destination=consentDestination();setSigningIn(true)}});
        }
        let view=h(Recovery);
        if(search.has('view')) {
          const setup=search.get('view')==='setup';
          session.set({access_token:'h.'+btoa(JSON.stringify({sub:'user',org:'tenant',enrollment:setup}))+'.s',requires_passkey_setup:setup,privacy_consent_accepted:!search.has('consent')});
          const top=createRootRoute();
          const login=createRoute({getParentRoute:()=>top,path:'/login',validateSearch:()=>({code:true}),component:Login});
          const enroll=createRoute({getParentRoute:()=>top,path:'/setup-passkey',component:SetupPasskey});
          const router=createRouter({routeTree:top.addChildren([login,enroll]),history:createMemoryHistory({initialEntries:[setup?'/setup-passkey':'/login?code=true']})});
          await router.load(); view=h(RouterProvider,{router});
          if(search.has('ended')) { session.expire(search.get('ended')); session.leave(); }
        }
        // A screen with a sheet over it, as the app draws one beside the router's root. A closed company's record marks its own lock.
        if(search.has('screen')) {
          window.heard=[];
          for(const [on,phase] of [[window,false],[document,true],[document,false]]) on.addEventListener('keydown',event=>window.heard.push(event.key),phase);
          const Screen=({children})=>{ useRoutePresentation('/screen',true); return children; };
          view=h('div',null,h(Screen,null,h('main',null,h('h1',null,'Pay register'),h('b',{style:{visibility:'visible'}},'2,857,500'),h('input',{'aria-label':'Note'}),h('p',{'data-lock':'closed'},'Read only'))),h(Recovery));
          document.body.insertAdjacentHTML('beforeend','<div class="overlay" id="sheet">Account number</div>');
        }
        // The app's font policy and boot (main.tsx) never swap a face into a drawn screen; this server keeps the upstream swap
        // faces, so they load before the first render, or one landing later rewraps text under a measurement.
        await Promise.allSettled([...document.fonts].map(face=>face.load()));
        root.render(h(QueryClientProvider,{client},view));
      ` : undefined,
      configureServer: vite => { vite.middlewares.use((req, res, next) => {
        if (req.url?.split("?")[0] !== "/reauth-test") return next();
        res.setHeader("Content-Type", "text/html"); res.end(`<!doctype html><html lang="ko"><head><title>${t("idle.reauth.title")}</title></head><body><div id="root"></div><script type="module" src="/reauth-test.js"></script></body></html>`);
      }); },
    }],
  });
  await server.listen();
  const browser = await chromium.launch();
  const page = await (await browser.newContext()).newPage();
  return { page, url: `${server.resolvedUrls!.local[0]}reauth-test`, close: async () => { await browser.close(); await server.close(); } };
}
