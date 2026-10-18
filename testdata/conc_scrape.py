import json,subprocess,time,os,datetime
import os; os.chdir(os.path.dirname(os.path.abspath(__file__)))  # paths below are next to this file
slugs=json.load(open('wm_slugs.json'))
os.makedirs('raw/wm/conc',exist_ok=True)
stamp=datetime.datetime.utcnow().isoformat()+'Z'
log=[]
for s in slugs:
    for cat in ('concentrate','wax'):
        p=1
        while True:
            f=f'raw/wm/conc/{s}_{cat}_p{p}.json'
            if not os.path.exists(f):
                subprocess.run(['curl','-sS','-m','40','-H','accept: application/json','-o',f,f'https://api-g.weedmaps.com/discovery/v1/listings/dispensaries/{s}/menu_items?page_size=150&page={p}&filter%5Bcategory_slugs%5D%5B%5D={cat}'])
                time.sleep(1.0)
            d=json.load(open(f))
            if 'data' not in d: log.append(('ERR',s,cat,p,str(d)[:150])); break
            tot=d['meta']['total_menu_items']
            if p*150>=tot or not d['data']['menu_items']: log.append((s,cat,tot,p)); break
            p+=1
json.dump({'scraped_at':stamp,'log':log},open('raw/wm/conc/_log.json','w'))
print(stamp); [print(l) for l in log]
