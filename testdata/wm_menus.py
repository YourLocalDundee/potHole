import json,subprocess,time,os,math
import os; os.chdir(os.path.dirname(os.path.abspath(__file__)))  # paths below are next to this file
slugs=json.load(open('wm_slugs.json'))
os.makedirs('raw/wm/menus',exist_ok=True)
for s in slugs:
    p=1
    while True:
        f=f'raw/wm/menus/{s}_p{p}.json'
        if not os.path.exists(f):
            for attempt in range(3):
                subprocess.run(['curl','-sS','-m','40','-H','accept: application/json','-o',f,f'https://api-g.weedmaps.com/discovery/v1/listings/dispensaries/{s}/menu_items?page_size=150&page={p}'])
                try: d=json.load(open(f)); break
                except Exception: time.sleep(5)
            time.sleep(1.0)
        d=json.load(open(f))
        if 'data' not in d: print('ERR',s,p,str(d)[:200]); break
        tot=d['meta']['total_menu_items']; n=len(d['data']['menu_items'])
        if p*150>=tot or n==0: print('done',s,tot,p); break
        p+=1
