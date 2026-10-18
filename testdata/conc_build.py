import json,glob,re,csv,collections,statistics
from fractions import Fraction
import os; os.chdir(os.path.dirname(os.path.abspath(__file__)))  # paths below are next to this file
stores={s['weedmaps_slug']:s for s in json.load(open('stores_merged.json')) if s['weedmaps_slug']}
TAX=json.load(open('tax_text.json'))
log=json.load(open('raw/wm/conc/_log.json'))
def frac(q):
    try: return float(Fraction(str(q)))
    except Exception: return None
NAME_W=[(r'(\d+(?:\.\d+)?)\s*(?:g|gr|gram|grams)\b',lambda m:float(m.group(1))),(r'\b(\d+(?:\.\d+)?)\s*oz\b',lambda m:float(m.group(1))*28),(r'\b1/8\b|\beighth\b',lambda m:3.5),(r'\b1/4\b|\bquarter\b',lambda m:7.0),(r'\b1/2\s*oz\b|\bhalf\s*oz\b',lambda m:14.0),(r'\boz\b|\bounce\b',lambda m:28.0)]
def nw(name):
    for pat,fn in NAME_W:
        m=re.search(pat,name,re.I)
        if m: return fn(m)
rows=[]; seen=set()
for f in sorted(glob.glob('raw/wm/conc/*_p*.json')):
    slug=re.match(r'.*/(.+)_(?:concentrate|wax)_p\d+\.json',f).group(1)
    st=stores[slug]
    for i in json.load(open(f))['data']['menu_items']:
        if (slug,i['id']) in seen: continue
        seen.add((slug,i['id']))
        ec=i.get('edge_category') or {}
        pt=(ec.get('ancestors') or [{}])[0].get('name') or ec.get('name') or ''
        if pt!='Concentrates': continue
        P=i.get('prices') or {}; tiers=[]
        for k in ('gram','ounce'):
            for t in P.get(k) or []:
                w=t.get('weight') or {}; g=w.get('value') if w.get('unit')=='g' else (w['value']*28 if w.get('unit')=='oz' else None)
                tiers.append((t.get('price'),t.get('original_price'),t.get('on_sale'),t.get('label'),g,f'price tier ({k})'))
        if not tiers:
            pr=i.get('price') or {}; g=None; src=''
            q=frac(pr.get('quantity'))
            if pr.get('unit')=='gram' and q: g=q; src='price unit (gram)'
            elif pr.get('unit')=='ounce' and q: g=q*28; src='price unit (ounce)'
            elif pr.get('compliance_net_mg'): g=pr['compliance_net_mg']/1000; src='compliance net weight'
            elif nw(i['name']): g=nw(i['name']); src='parsed from name'
            tiers.append((pr.get('price'),pr.get('original_price'),pr.get('on_sale'),pr.get('label'),g,src))
        n=nw(i['name'])
        for ti,(price,orig,sale,label,g,src) in enumerate(tiers,1):
            flags=[]
            if g and n and src!='parsed from name' and len(tiers)==1 and abs(g-n)/max(g,n)>0.2: flags.append(f'name says {n:g} g but price is for {g:g} g')
            size=None
            if g:
                for s in (1,7,14,28):
                    if abs(g-s)<=0.05: size=s
            rows.append(dict(size_bucket_g=size,store=st['weedmaps_name'],city=st['city'],in_test1=st['in_test1'],in_test2=st['in_test2'],name=i['name'],brand=(i.get('brand_endorsement') or {}).get('brand_name') or '',subtype=ec.get('name') or '',
                price=price,original_price=orig,on_sale=sale,price_label=label,weight_g=round(g,3) if g else None,weight_source=src,price_per_g=round(price/g,2) if price and g else None,
                taxes_included_flag=None,store_text_says_out_the_door=bool([h for h in TAX.get(slug,[]) if re.search(r'otd|out the door|tax-included',h,re.I)]),flags='; '.join(flags),
                item_id=i['id'],item_url=f"https://weedmaps.com/dispensaries/{slug}/menu/{i['slug']}",scraped_at=log['scraped_at']))
meta=json.load(open('wm_meta.json'))
for r in rows:
    slug=r['item_url'].split('/dispensaries/')[1].split('/')[0]; r['taxes_included_flag']=meta.get(slug,{}).get('has_taxes_included')
sel=[r for r in rows if r['size_bucket_g']]
sel.sort(key=lambda r:(r['size_bucket_g'],r['price_per_g']))
cols=list(sel[0].keys())
with open('out/concentrates_1_7_14_28g.csv','w',newline='') as f:
    w=csv.DictWriter(f,fieldnames=cols); w.writeheader(); w.writerows(sel)
print('concentrate price rows',len(rows),'in 1/7/14/28 g',len(sel),'no weight',sum(1 for r in rows if not r['weight_g']))
for s in (1,7,14,28):
    for t in ('in_test1','in_test2'):
        v=[r for r in sel if r['size_bucket_g']==s and r[t]]
        if v:
            pp=[r['price_per_g'] for r in v]
            print(f'{s}g {t}: {len(v)} rows from {len(set(r["store"] for r in v))} stores, $/g min {min(pp)} median {statistics.median(pp)} max {max(pp)}')
for s in (1,7,14,28):
    v=[r for r in sel if r['size_bucket_g']==s and r['in_test1']][:3]
    for r in v: print(' cheapest',s,'g test1 |',r['store'],'|',r['name'],'|',r['price'],r['price_label'],r['price_per_g'],r['flags'])
