_n=[0]
def _id():
    _n[0]+=1; return 'k%d'%_n[0]
G='#b4e061'
def mark(size, stroke='#f5f5f5', drop=G, sw=4, label='Absinthe', style=''):
    i=_id()
    return ('<svg viewBox="0 0 64 64" style="width: %spx; height: %spx; flex-shrink: 0; %s" role="img" aria-label="%s">'
      '<defs><mask id="%s"><rect width="64" height="64" fill="#fff"/><path d="M44.6 7h3.6l-2.6 10.6H42Z" fill="#000"/></mask></defs>'
      '<rect x="6" y="11" width="52" height="28" rx="14" fill="none" stroke="%s" stroke-width="%s" mask="url(#%s)"/>'
      '<path d="M21.5 31.5 24.5 18.5M30.5 31.5 33.5 18.5M39.5 31.5 42.5 18.5" fill="none" stroke="%s" stroke-width="%s" stroke-linecap="round"/>'
      '<path d="M32 42.5c-3.4 4.4-6.2 7.6-6.2 10.6a6.2 6.2 0 0 0 12.4 0c0-3-2.8-6.2-6.2-10.6Z" fill="%s"/></svg>') % (size,size,style,label,i,stroke,sw,i,stroke,sw,drop)
def wordmark(px, color='#f5f5f5', dot=G):
    return ('<span class="wm" style="font-size: %spx; color: %s">abs<span class="wm-i" style="--dot: %s">ı</span>nthe</span>') % (px,color,dot)
def lockup(px, color='#f5f5f5', dot=G, gap=None):
    m=int(px*1.25); g=gap or int(px*0.38)
    return '<span style="display: inline-flex; align-items: center; gap: %spx">%s%s</span>' % (g, mark(m,color,dot), wordmark(px,color,dot))
def icon(size, radius=None, bg='#0a0a0a', border='#1f1f1f', stroke='#f5f5f5', drop=G):
    r=radius if radius is not None else int(size*0.225)
    return ('<span style="width: %spx; height: %spx; border-radius: %spx; background: %s; border: 1px solid %s; display: inline-flex; align-items: center; justify-content: center; flex-shrink: 0; box-shadow: 0 8px 24px -8px rgba(0,0,0,.6)">%s</span>') % (size,size,r,bg,border,mark(int(size*0.64),stroke,drop, sw=4 if size>40 else 5.5, label='Icône Absinthe'))
def mark_solid(size, fill='#f5f5f5', cut='#000', drop=G):
    return ('<svg viewBox="0 0 64 64" style="width: %spx; height: %spx; flex-shrink: 0" role="img" aria-label="Absinthe, version pleine">'
      '<rect x="4" y="9" width="56" height="32" rx="16" fill="%s"/>'
      '<path d="M21 32 24.5 18M30.5 32 34 18M40 32 43.5 18" fill="none" stroke="%s" stroke-width="5" stroke-linecap="round"/>'
      '<path d="M32 43c-3.6 4.6-6.6 8-6.6 11.2a6.6 6.6 0 0 0 13.2 0c0-3.2-3-6.6-6.6-11.2Z" fill="%s"/></svg>') % (size,size,fill,cut,drop)
