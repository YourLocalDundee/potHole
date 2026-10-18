import re,json,subprocess,time,os,sys
import os; os.chdir(os.path.dirname(os.path.abspath(__file__)))  # paths below are next to this file
towns=['miami','commerce','quapaw','picher','wyandotte','afton','fairland','grove','jay','vinita','welch','bluejacket','nowata','delaware','south-coffeyville','lenapah','copan','dewey','bartlesville','ochelata','chelsea','ketchum','langley','disney','big-cabin','colcord','kansas']
stores={}; log=[]
for t in towns:
    for p in range(1,6):
        f=f'raw/leafly/{t}_p{p}.html'
        if not os.path.exists(f):
            url=f'https://www.leafly.com/dispensaries/oklahoma/{t}'+(f'?page={p}' if p>1 else '')
            code=subprocess.run(['curl','-sS','-m','30','-L','-o',f,'-w','%{http_code}',url],capture_output=True,text=True).stdout
            time.sleep(1.5)
        else: code='cached'
        h=open(f).read()
        m=re.search(r'<script id="__NEXT_DATA__" type="application/json">(.*?)</script>',h,re.S)
        if not m: log.append((t,p,code,'no data')); break
        pp=json.loads(m.group(1))['props']['pageProps']
        loc=pp.get('pageLocation',{})
        sd=(pp.get('storeLocatorResults') or {}).get('data') or {}
        new=0; n=0; maxd=0
        for k in ('organicStores','sponsoredStores','spotlightStores'):
            for s in sd.get(k,[]) or []:
                n+=1; maxd=max(maxd,s.get('distanceMi') or 0)
                if s['id'] not in stores: new+=1
                stores[s['id']]=s
        log.append((t,p,code,loc.get('formattedLocation'),n,new,maxd))
        if n<30 or maxd>40: break
for l in log: print(l)
json.dump(stores,open('raw/leafly/stores.json','w'))
print('unique stores',len(stores))
