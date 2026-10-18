import json,glob,re,csv,collections,os
from fractions import Fraction
import os; os.chdir(os.path.dirname(os.path.abspath(__file__)))  # paths below are next to this file
stores={s['weedmaps_slug']:s for s in json.load(open('stores_merged.json')) if s['weedmaps_slug']}
slugs=json.load(open('wm_slugs.json'))
def frac(q):
    try: return float(Fraction(str(q)))
    except Exception:
        try: return float(q)
        except Exception: return None
NAME_W=[(r'(\d+(?:\.\d+)?)\s*(?:g|gr|gram|grams)\b',lambda m:float(m.group(1))),
        (r'\b(\d+(?:\.\d+)?)\s*oz\b',lambda m:float(m.group(1))*28),
        (r'\b1/8\b|\beighth\b',lambda m:3.5),(r'\b1/4\b|\bquarter\b',lambda m:7.0),(r'\b1/2\s*oz\b|\bhalf\s*oz\b',lambda m:14.0),(r'\boz\b|\bounce\b',lambda m:28.0)]
WEIGHT_TYPES={'Flower','Pre-rolls','Infused Pre-rolls','Concentrates','Vape Pens'}
rows=[]; meta={}
TAX=json.load(open('tax_text.json'))
for s in slugs:
    files=sorted(glob.glob(f'raw/wm/menus/{s}_p*.json'),key=lambda f:int(re.search(r'_p(\d+)\.json',f).group(1)))
    items=[]
    for f in files:
        d=json.load(open(f)); items+=d['data']['menu_items']
        if f.endswith('_p1.json'): meta[s]=d['meta']
    st=stores[s]
    for i in items:
        ec=i.get('edge_category') or {}
        ptype=(ec.get('ancestors') or [{}])[0].get('name') or ec.get('name') or ''
        P=i.get('prices') or {}
        tiers=[]
        for k in ('gram','ounce'):
            for t in (P.get(k) or []):
                wv=(t.get('weight') or {}); wg=None
                if wv.get('unit')=='g': wg=wv.get('value')
                elif wv.get('unit')=='oz' and wv.get('value') is not None: wg=wv['value']*28
                tiers.append(dict(price=t.get('price'),orig=t.get('original_price'),on_sale=t.get('on_sale'),label=t.get('label'),w=wg,wsrc=f'price tier ({k})',wm_ppg=t.get('gram_unit_price')))
        if not tiers:
            pr=i.get('price') or {}
            unit=pr.get('unit'); qty=pr.get('quantity'); w=None; wsrc=''
            if unit=='gram' and frac(qty): w=frac(qty); wsrc='price unit (gram)'
            elif unit=='ounce' and frac(qty): w=frac(qty)*28; wsrc='price unit (ounce x 28)'
            elif pr.get('compliance_net_mg'): w=pr['compliance_net_mg']/1000; wsrc='compliance_net_mg'
            else:
                for pat,fn in NAME_W:
                    m=re.search(pat,i['name'],re.I)
                    if m: w=fn(m); wsrc='parsed from name'; break
            tiers.append(dict(price=pr.get('price'),orig=pr.get('original_price'),on_sale=pr.get('on_sale'),label=pr.get('label'),w=w,wsrc=wsrc,wm_ppg=None))
        nw=None
        for pat,fn in NAME_W:
            m=re.search(pat,i['name'],re.I)
            if m: nw=fn(m); break
        ag=(i.get('metrics') or {}).get('aggregates') or {}
        thc=ag.get('thc'); thcu=ag.get('thc_unit')
        be=i.get('brand_endorsement') or {}
        thc_mg = thc if thcu=='mg' and thc else None
        for ti,t in enumerate(tiers):
            price=t['price']; w=t['w']; wsrc=t['wsrc']
            flags=[]
            if w and nw and wsrc!='parsed from name' and len(tiers)==1 and abs(w-nw)/max(w,nw)>0.2: flags.append(f'name says {nw:g} g but price unit says {w:g} g')
            ppg = round(price/w,2) if (price and w and ptype in WEIGHT_TYPES) else None
            pp100 = round(price/thc_mg*100,2) if (price and thc_mg and ptype in ('Edibles','Drinks')) else None
            rows.append(dict(store=st['weedmaps_name'],weedmaps_slug=s,city=st['city'],state=st['state'],in_test1=st['in_test1'],in_test2=st['in_test2'],
                item_id=i['id'],price_tier=ti+1,name=i['name'],brand=be.get('brand_name') or '',product_type=ptype,subtype=ec.get('name') or '',strain_type_field=i['category']['name'],
                price=price,original_price=t['orig'],on_sale=t['on_sale'],price_label=t['label'],weight_g=round(w,3) if w else None,weight_source=wsrc,
                price_per_g=ppg,weedmaps_price_per_g=t['wm_ppg'],thc=thc if thc else None,thc_unit=thcu if thc else '',thc_mg=thc_mg,price_per_100mg_thc=pp100,
                updated_at=i.get('updated_at'),menu_updated_at=meta[s].get('updated_at'),taxes_included_flag=meta[s].get('has_taxes_included'),store_text_says_out_the_door=bool([h for h in TAX.get(s,[]) if re.search(r'otd|out the door|tax-included',h,re.I)]),flags='; '.join(flags),
                item_url=f"https://weedmaps.com/dispensaries/{s}/menu/{i['slug']}"))
    exp=meta[s]['total_menu_items']
    if len(items)!=exp: print('COUNT MISMATCH',s,len(items),exp)
import statistics
for t in WEIGHT_TYPES:
    v=sorted(r['price_per_g'] for r in rows if r['product_type']==t and r['price_per_g'])
    q=statistics.quantiles(v,n=100); lo,hi=q[0],q[-1]
    for r in rows:
        if r['product_type']==t and r['price_per_g'] and (r['price_per_g']<lo or r['price_per_g']>hi):
            r['flags']=(r['flags']+'; ' if r['flags'] else '')+f'price per gram outside 1st-99th percentile for {t} ({lo:.2f}-{hi:.2f})'
    for r in rows:
        if r['product_type']==t and not r['price_per_g']:
            r['flags']=(r['flags']+'; ' if r['flags'] else '')+'no weight found'
cols=list(rows[0].keys())
with open('out/menu_items.csv','w',newline='') as f:
    wr=csv.DictWriter(f,fieldnames=cols); wr.writeheader(); wr.writerows(rows)
json.dump(meta,open('wm_meta.json','w'))
print(len(rows),'items from',len(slugs),'stores')
print(collections.Counter(r['product_type'] for r in rows))
print('weight source',collections.Counter(r['weight_source'] for r in rows if r['product_type'] in WEIGHT_TYPES))
print('flagged',sum(1 for r in rows if r['flags']),collections.Counter(r['flags'].split(' (')[0].split(' but')[0][:40] for r in rows if r['flags']).most_common(8))
print('taxes flag',collections.Counter(m.get('has_taxes_included') for m in meta.values()))
