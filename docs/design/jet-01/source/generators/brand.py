import sys
sys.path.insert(0, '/home/claude/absinthe/gen')
from marks import mark, mark_solid, wordmark, lockup, icon, G

HELMET = open('/home/claude/absinthe/brand_helmet.txt').read()

def page(fname, title, w, h, body, bg='#000'):
    html = ('<!doctype html>\n<html lang="fr">\n<head>\n<meta charset="utf-8">\n<title>%s</title>\n'
            '<script src="./support.js"></script>\n</head>\n<body>\n<x-dc>\n%s\n'
            '<div class="br" style="position: relative; width: %spx; height: %spx; overflow: hidden; background: %s">\n%s\n</div>\n</x-dc>\n'
            '<script type="text/x-dc" data-dc-script data-props=\'{"$preview":{"width":%s,"height":%s}}\'>\n'
            'class Component extends DCLogic {\n  renderVals() {\n    return {};\n  }\n}\n</script>\n</body>\n</html>\n') % (title, HELMET, w, h, bg, body, w, h)
    open('/home/claude/absinthe/project/' + fname, 'w').write(html)

def header(num, name):
    return ('<div style="display: flex; align-items: center; gap: 16px; padding: 48px 72px 0">'
            '<span class="mono" style="font-size: 12px; color: %s">%s</span><span class="lbl">%s</span>'
            '<span style="flex: 1; height: 1px; background: #1f1f1f"></span>%s</div>') % (G, num, name, lockup(14, '#8e8e93', '#8e8e93'))

SLOTS = ('<svg aria-hidden="true" style="position: absolute; inset: 0; width: 100%%; height: 100%%"><defs><pattern id="%s" width="36" height="36" patternUnits="userSpaceOnUse">'
         '<path d="M14 24 16.6 12M22 24 24.6 12" stroke="%s" stroke-width="3" stroke-linecap="round"/></pattern></defs><rect width="100%%" height="100%%" fill="url(#%s)"/></svg>')

# ---------- 1. Couverture ----------
cover = '''
%s
<div style="position: absolute; right: -60px; top: 50%%; transform: translateY(-50%%); opacity: .9">%s</div>
<div style="position: absolute; inset: 0; padding: 64px 72px; display: flex; flex-direction: column">
  <div style="display: flex; align-items: center; gap: 12px"><span class="lbl">Identité de marque</span><span class="lbl" style="color: #3a3a3d">·</span><span class="lbl">v1 · décembre 2026</span><span style="flex: 1"></span><span class="lbl">un outil coresys</span></div>
  <div style="flex: 1; display: flex; flex-direction: column; justify-content: center; gap: 28px">
    %s
    <p class="serif" style="margin: 0; font-size: 64px; line-height: 1; color: #e3f1cf">Code, distillé.</p>
    <p style="margin: 0; max-width: 520px; font-size: 17px; line-height: 1.6; color: #8e8e93">L'IDE de CoreSys pour Rust, Tauri, Slint et le web. Rapide, sobre, personnalisable, avec les agents à portée de main.</p>
  </div>
  <div style="display: flex; gap: 8px; align-items: center">
    <span style="width: 56px; height: 20px; border-radius: 4px; background: #b4e061"></span>
    <span style="width: 56px; height: 20px; border-radius: 4px; background: #e3f1cf"></span>
    <span style="width: 56px; height: 20px; border-radius: 4px; background: #1e2e10; border: 1px solid #2c4512"></span>
    <span style="width: 56px; height: 20px; border-radius: 4px; background: #f5f3ea"></span>
    <span style="width: 56px; height: 20px; border-radius: 4px; background: #0a0a0a; border: 1px solid #1f1f1f"></span>
    <span style="width: 56px; height: 20px; border-radius: 4px; background: #c9a54e"></span>
    <span style="flex: 1"></span><span class="mono" style="font-size: 12px; color: #8e8e93">absinthe.coresys.dev</span>
  </div>
</div>
''' % (SLOTS % ('slc', '#0f0f0f', 'slc'),
       mark(620, '#141414', '#1e2e10', label='Signe Absinthe, décoratif'),
       lockup(150))
page('Brand-Cover.dc.html', 'Absinthe — couverture', 1440, 900, cover)

# ---------- 2. Concept et pistes ----------
def explo(svg, letter, name, text, chosen=False):
    tag = '<span style="font-size: 10px; font-weight: 600; letter-spacing: .06em; text-transform: uppercase; color: #1e2e10; background: #b4e061; border-radius: 999px; padding: 3px 8px">Retenue</span>' if chosen else ''
    border = 'border-color: #4f7a12' if chosen else ''
    return ('<div class="card" style="display: flex; flex-direction: column; overflow: hidden; %s">'
            '<div style="height: 240px; display: flex; align-items: center; justify-content: center; border-bottom: 1px solid #1f1f1f; background: #000">%s</div>'
            '<div style="padding: 18px 20px; display: flex; flex-direction: column; gap: 8px">'
            '<div style="display: flex; align-items: center; gap: 10px"><span class="mono" style="font-size: 12px; color: #8e8e93">%s</span><span style="font-weight: 600; font-size: 16px; flex: 1">%s</span>%s</div>'
            '<p style="margin: 0; font-size: 13px; line-height: 1.55; color: #8e8e93">%s</p></div></div>') % (border, svg, letter, name, tag, text)

louche = ('<svg viewBox="0 0 64 64" style="width: 150px; height: 150px" role="img" aria-label="Piste B, louche"><defs><clipPath id="lc"><circle cx="32" cy="32" r="22"/></clipPath></defs>'
          '<g clip-path="url(#lc)"><path d="M6 36c4.3-3.4 8.7-3.4 13 0s8.7 3.4 13 0 8.7-3.4 13 0 8.7 3.4 13 0V60H6Z" fill="#b4e061"/></g>'
          '<circle cx="32" cy="32" r="22" fill="none" stroke="#f5f5f5" stroke-width="4"/></svg>')
verre = ('<svg viewBox="0 0 64 64" style="width: 150px; height: 150px; fill: none; stroke: #f5f5f5; stroke-width: 4; stroke-linecap: round; stroke-linejoin: round" role="img" aria-label="Piste C, verre à réservoir">'
         '<path d="M16 8 26 34M48 8 38 34"/><circle cx="32" cy="40" r="7" fill="#b4e061" stroke="none"/><path d="M32 47v9M22 57h20"/></svg>')
sucre = ('<svg viewBox="0 0 64 64" style="width: 150px; height: 150px" role="img" aria-label="Piste D, goutte et sucre">'
         '<path d="M32 6C24 17 14 27 14 38a18 18 0 0 0 36 0C50 27 40 17 32 6Z" fill="none" stroke="#f5f5f5" stroke-width="4" stroke-linejoin="round"/>'
         '<rect x="25" y="32" width="14" height="14" rx="2.5" fill="#b4e061" transform="rotate(14 32 39)"/></svg>')

concept = header('01', 'Concept') + '''
<div style="display: flex; gap: 72px; padding: 48px 72px 0">
  <div style="width: 440px; flex-shrink: 0; display: flex; flex-direction: column; gap: 22px">
    <h1 style="margin: 0; font-size: 44px; line-height: 1.1; font-weight: 600; letter-spacing: -.02em">Le rituel, <span class="serif" style="font-size: 52px; color: #e3f1cf">goutte à goutte.</span></h1>
    <p style="margin: 0; font-size: 15px; line-height: 1.7; color: #b5b5ba">Une cuillère perforée posée sur le verre, un morceau de sucre, de l'eau versée lentement. Le vert se trouble peu à peu : c'est la louche. Rien n'est brusque, tout est précis.</p>
    <p style="margin: 0; font-size: 15px; line-height: 1.7; color: #b5b5ba">Absinthe reprend ce geste. Un cadre net, des itérations courtes, et un résultat qui se révèle à mesure. Les perforations de la cuillère deviennent les <span class="mono" style="color: #f5f5f5">///</span> des commentaires de doc Rust.</p>
    <div style="display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; margin-top: 8px">
      <div class="card" style="padding: 14px 16px"><div class="lbl" style="color: #b4e061">Précis</div><div style="font-size: 13px; margin-top: 6px; color: #b5b5ba">Un outil exact, sans geste inutile.</div></div>
      <div class="card" style="padding: 14px 16px"><div class="lbl" style="color: #b4e061">Sobre</div><div style="font-size: 13px; margin-top: 6px; color: #b5b5ba">Noir, une seule couleur, du calme.</div></div>
      <div class="card" style="padding: 14px 16px"><div class="lbl" style="color: #b4e061">Itératif</div><div style="font-size: 13px; margin-top: 6px; color: #b5b5ba">Une goutte à la fois, mesurée.</div></div>
      <div class="card" style="padding: 14px 16px"><div class="lbl" style="color: #b4e061">Un peu de caractère</div><div style="font-size: 13px; margin-top: 6px; color: #b5b5ba">Une pointe de Belle Époque, jamais de folklore.</div></div>
    </div>
  </div>
  <div style="flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 16px">
    <div class="lbl">Pistes explorées pour le signe</div>
    <div style="display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 16px">
      %s
      %s
      %s
      %s
    </div>
  </div>
</div>
''' % (explo(mark(170), 'A', 'Cuillère ///', 'La cuillère perforée vue de dessus, ses fentes en <span class="mono">///</span> et la goutte verte qui tombe. Coupure à 14° comme les signes CoreSys.', True),
       explo(louche, 'B', 'Louche', 'Le verre vu de dessus au moment où il se trouble. Simple, mais proche d\'un logo de boisson.'),
       explo(verre, 'C', 'Verre à réservoir', 'La silhouette du verre Pontarlier, réservoir en vert. Lisible, très littéral.'),
       explo(sucre, 'D', 'Goutte et sucre', 'Le sucre qui fond dans la goutte. Doux, perd le lien avec le code.'))
page('Brand-Concept.dc.html', 'Absinthe — concept et pistes', 1440, 1000, concept)

# ---------- 3. Logo ----------
grid_lines = ''.join('<path d="M%d 0V64M0 %dH64" stroke="#1a2a10" stroke-width=".15"/>' % (i, i) for i in range(0, 65, 4))
construction = ('<div style="position: relative; width: 440px; height: 440px; flex-shrink: 0">'
                '<svg viewBox="0 0 64 64" style="position: absolute; inset: 0; width: 440px; height: 440px" aria-hidden="true">%s'
                '<circle cx="20" cy="25" r="14" fill="none" stroke="#2c4512" stroke-width=".25" stroke-dasharray="1 1"/><circle cx="44" cy="25" r="14" fill="none" stroke="#2c4512" stroke-width=".25" stroke-dasharray="1 1"/>'
                '<path d="M38 52 46.6 14.6" stroke="#4f7a12" stroke-width=".3" stroke-dasharray="1 1"/></svg>'
                '<div style="position: absolute; inset: 0; display: flex; align-items: center; justify-content: center">%s</div>'
                '</div>') % (grid_lines, mark(440))

def anat(n, t, d):
    return ('<div style="display: flex; gap: 14px"><span class="mono" style="width: 26px; height: 26px; border-radius: 999px; border: 1px solid #2c4512; color: #b4e061; font-size: 12px; display: flex; align-items: center; justify-content: center; flex-shrink: 0">%s</span>'
            '<div style="display: flex; flex-direction: column; gap: 4px"><span style="font-weight: 600; font-size: 15px">%s</span><span style="font-size: 13px; line-height: 1.55; color: #8e8e93">%s</span></div></div>') % (n, t, d)

def tile(content, bg, label, border='#1f1f1f', fg='#8e8e93'):
    return ('<div style="display: flex; flex-direction: column; gap: 10px"><div style="height: 180px; border-radius: 14px; background: %s; border: 1px solid %s; display: flex; align-items: center; justify-content: center">%s</div>'
            '<span style="font-size: 12px; color: %s">%s</span></div>') % (bg, border, content, fg, label)

def dont(content, label):
    return ('<div style="display: flex; flex-direction: column; gap: 8px"><div style="position: relative; height: 110px; border-radius: 12px; background: #0a0a0a; border: 1px solid #1f1f1f; display: flex; align-items: center; justify-content: center; overflow: hidden">%s'
            '<svg viewBox="0 0 24 24" style="position: absolute; top: 8px; right: 8px; width: 18px; height: 18px; fill: none; stroke: #f87171; stroke-width: 2; stroke-linecap: round" aria-hidden="true"><circle cx="12" cy="12" r="9.5"/><path d="m15 9-6 6M9 9l6 6"/></svg></div>'
            '<span style="font-size: 12px; color: #8e8e93">%s</span></div>') % (content, label)

logo = header('02', 'Logo') + '''
<div style="display: flex; gap: 64px; padding: 40px 72px 0; align-items: center">
  %s
  <div style="flex: 1; display: flex; flex-direction: column; gap: 22px">
    <h2 style="margin: 0; font-size: 32px; font-weight: 600; letter-spacing: -.02em">Le signe</h2>
    %s
    %s
    %s
    %s
    <div style="display: flex; gap: 24px; padding-top: 14px; border-top: 1px solid #1f1f1f; font-size: 13px; color: #8e8e93">
      <span>Grille de 64 · trait de 4</span><span>Fentes et coupure à 14°</span><span>Zone de protection : la hauteur de la goutte</span>
    </div>
  </div>
</div>
<div style="padding: 48px 72px 0; display: flex; flex-direction: column; gap: 16px">
  <div class="lbl">Déclinaisons</div>
  <div style="display: grid; grid-template-columns: repeat(5, minmax(0, 1fr)); gap: 16px">
    %s
    %s
    %s
    %s
    %s
  </div>
</div>
<div style="display: flex; gap: 48px; padding: 40px 72px 0">
  <div style="display: flex; flex-direction: column; gap: 16px; width: 420px; flex-shrink: 0">
    <div class="lbl">Tailles minimales</div>
    <div style="display: flex; align-items: flex-end; gap: 22px">
      <div style="display: flex; flex-direction: column; gap: 8px; align-items: center">%s<span class="mono" style="font-size: 11px; color: #8e8e93">48</span></div>
      <div style="display: flex; flex-direction: column; gap: 8px; align-items: center">%s<span class="mono" style="font-size: 11px; color: #8e8e93">32</span></div>
      <div style="display: flex; flex-direction: column; gap: 8px; align-items: center">%s<span class="mono" style="font-size: 11px; color: #8e8e93">24</span></div>
      <div style="display: flex; flex-direction: column; gap: 8px; align-items: center">%s<span class="mono" style="font-size: 11px; color: #8e8e93">16 · pleine</span></div>
    </div>
    <p style="margin: 0; font-size: 13px; line-height: 1.55; color: #8e8e93">Sous 24 px, la version pleine remplace la version au trait : les fentes restent lisibles jusqu'à 16 px.</p>
  </div>
  <div style="flex: 1; display: flex; flex-direction: column; gap: 16px">
    <div class="lbl">À éviter</div>
    <div style="display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 14px">
      %s
      %s
      %s
      %s
    </div>
  </div>
</div>
''' % (construction,
       anat('1', 'La cuillère', 'Une gélule de 52 × 28, rayon plein. La coupure en haut à droite reprend la signature des signes CoreSys.'),
       anat('2', 'Les fentes ///', 'Trois perforations inclinées à 14°. On y lit aussi les commentaires de documentation Rust.'),
       anat('3', 'La goutte', 'Le seul élément en couleur, en Fée verte. Elle porte l\'énergie du signe : ce qui sort de l\'outil.'),
       anat('4', 'Le logotype', 'Sora Semibold, minuscules, approche serrée. Le point du i devient la goutte.'),
       tile(lockup(30), '#000', 'Horizontal · fond noir'),
       tile(lockup(30, '#1e2e10', '#4f7a12'), '#f5f3ea', 'Horizontal · fond Sucre', '#f5f3ea'),
       tile('<span style="display: flex; flex-direction: column; align-items: center; gap: 12px">%s%s</span>' % (mark(64), wordmark(26)), '#0a0a0a', 'Vertical'),
       tile(lockup(30, '#1e2e10', '#1e2e10'), '#b4e061', 'Monochrome · fond Fée verte', '#b4e061'),
       tile(mark(96, '#e3f1cf', '#b4e061'), '#1e2e10', 'Signe seul · fond Bouteille', '#2c4512'),
       mark(48), mark(32), mark(24, sw=5), mark_solid(16),
       dont('<span style="transform: rotate(-18deg); display: inline-flex">%s</span>' % mark(60), 'Pas de rotation'),
       dont(mark(60, '#f5f5f5', '#60a5fa'), 'Pas d\'autre couleur pour la goutte'),
       dont('<span style="filter: drop-shadow(0 0 14px #b4e061)">%s</span>' % mark(60), 'Pas de halo ni d\'effet'),
       dont('<span style="display: inline-flex; transform: scaleX(1.4)">%s</span>' % mark(56), 'Pas de déformation'))
page('Brand-Logo.dc.html', 'Absinthe — logo', 1440, 1240, logo)

# ---------- 4. Couleurs ----------
def sw(name, hexv, role, fg='#000', border='transparent', w='1fr'):
    return ('<div style="display: flex; flex-direction: column; border-radius: 14px; overflow: hidden; border: 1px solid %s">'
            '<div style="height: 200px; background: %s; padding: 18px; display: flex; flex-direction: column; justify-content: flex-end; color: %s">'
            '<span style="font-size: 20px; font-weight: 600">%s</span><span class="mono" style="font-size: 12px; opacity: .8">%s</span></div>'
            '<div style="padding: 14px 18px; background: #0a0a0a; font-size: 12.5px; line-height: 1.5; color: #8e8e93; flex: 1">%s</div></div>') % (border, hexv, fg, name, hexv, role)

scale = [('50', '#f4faea', '#000'), ('100', '#e3f1cf', '#000'), ('200', '#cde89f', '#000'), ('300', '#b4e061', '#000'), ('400', '#98c843', '#000'),
         ('500', '#7aa82f', '#000'), ('600', '#4f7a12', '#fff'), ('700', '#3f6212', '#fff'), ('800', '#2c4512', '#fff'), ('900', '#1e2e10', '#fff'), ('950', '#121b0a', '#fff')]
scale_html = ''.join('<div style="flex: 1; height: 88px; background: %s; color: %s; padding: 10px; display: flex; flex-direction: column; justify-content: space-between"><span class="mono" style="font-size: 11px; font-weight: 500">%s</span><span class="mono" style="font-size: 10px; opacity: .8">%s</span></div>' % (h, f, n, h) for n, h, f in scale)

def tokrow(tok, dark, light, note):
    return ('<tr><td class="mono" style="padding: 10px 0; border-bottom: 1px solid #1f1f1f; font-size: 12px">%s</td>'
            '<td style="padding: 10px 0; border-bottom: 1px solid #1f1f1f"><span style="display: inline-flex; align-items: center; gap: 8px"><span style="width: 14px; height: 14px; border-radius: 4px; background: %s; border: 1px solid #2a2a2a"></span><span class="mono" style="font-size: 12px">%s</span></span></td>'
            '<td style="padding: 10px 0; border-bottom: 1px solid #1f1f1f"><span style="display: inline-flex; align-items: center; gap: 8px"><span style="width: 14px; height: 14px; border-radius: 4px; background: %s; border: 1px solid #2a2a2a"></span><span class="mono" style="font-size: 12px">%s</span></span></td>'
            '<td style="padding: 10px 0; border-bottom: 1px solid #1f1f1f; font-size: 12.5px; color: #8e8e93">%s</td></tr>') % (tok, dark, dark, light, light, note)

colors = header('03', 'Couleurs') + '''
<div style="padding: 40px 72px 0; display: grid; grid-template-columns: 1.6fr 1fr 1fr 1fr 1fr; gap: 14px">
  %s
  %s
  %s
  %s
  %s
</div>
<div style="padding: 36px 72px 0; display: flex; flex-direction: column; gap: 14px">
  <div class="lbl">Gamme Fée verte</div>
  <div style="display: flex; border-radius: 14px; overflow: hidden">%s</div>
</div>
<div style="display: flex; gap: 48px; padding: 36px 72px 0">
  <div style="flex: 1.4; display: flex; flex-direction: column; gap: 10px">
    <div class="lbl">Dans l'interface · jetons cscl-ui</div>
    <table style="width: 100%%; border-collapse: collapse; text-align: left">
      <thead><tr class="lbl"><th style="padding: 8px 0; font-weight: 500; border-bottom: 1px solid #1f1f1f">Jeton</th><th style="padding: 8px 0; font-weight: 500; border-bottom: 1px solid #1f1f1f">Sombre</th><th style="padding: 8px 0; font-weight: 500; border-bottom: 1px solid #1f1f1f">Clair</th><th style="padding: 8px 0; font-weight: 500; border-bottom: 1px solid #1f1f1f">Usage</th></tr></thead>
      <tbody>%s%s%s</tbody>
    </table>
    <p style="margin: 6px 0 0; font-size: 12.5px; color: #8e8e93; line-height: 1.55">Tout le reste vient des jetons partagés de cscl-ui (fonds, bordures, texte, attention, danger). Le vert marque l'état et l'action principale, jamais la décoration.</p>
  </div>
  <div style="flex: 1; display: flex; flex-direction: column; gap: 10px">
    <div class="lbl">Contrastes vérifiés</div>
    <div style="display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px">
      <div style="border-radius: 12px; background: #000; border: 1px solid #1f1f1f; padding: 16px; color: #b4e061"><div style="font-size: 22px; font-weight: 600">Aa</div><div class="mono" style="font-size: 12px; margin-top: 6px">13,8:1 · AAA</div></div>
      <div style="border-radius: 12px; background: #b4e061; padding: 16px; color: #1e2e10"><div style="font-size: 22px; font-weight: 600">Aa</div><div class="mono" style="font-size: 12px; margin-top: 6px">9,5:1 · AAA</div></div>
      <div style="border-radius: 12px; background: #fff; padding: 16px; color: #4f7a12"><div style="font-size: 22px; font-weight: 600">Aa</div><div class="mono" style="font-size: 12px; margin-top: 6px">5,1:1 · AA</div></div>
      <div style="border-radius: 12px; background: #e3f1cf; padding: 16px; color: #1e2e10"><div style="font-size: 22px; font-weight: 600">Aa</div><div class="mono" style="font-size: 12px; margin-top: 6px">12,2:1 · AAA</div></div>
    </div>
  </div>
</div>
''' % (sw('Fée verte', '#b4e061', 'Couleur d\'accent. La goutte, l\'état actif, le bouton principal. Une seule par écran.', '#1e2e10'),
       sw('Louche', '#e3f1cf', 'Le vert troublé. Accroches, fonds de marque clairs, accent atténué en thème clair.', '#1e2e10'),
       sw('Bouteille', '#1e2e10', 'Vert profond du flacon. Fonds de marque, texte sur Fée verte.', '#e3f1cf', '#2c4512'),
       sw('Comptoir', '#000000', 'Le fond noir de cscl-ui. La marque vit d\'abord dans le noir.', '#f5f5f5', '#1f1f1f'),
       sw('Laiton', '#c9a54e', 'Le métal des cuillères et fontaines. Illustration et objets seulement, jamais dans l\'interface.', '#1e1608'),
       scale_html,
       tokrow('--color-accent', '#b4e061', '#4f7a12', 'Sélection, focus, action principale'),
       tokrow('--color-accent-muted', '#252c18', '#e3f1cf', 'Fond d\'un élément sélectionné'),
       tokrow('--font-sans', '#f5f5f5', '#111111', 'Sora, auto-hébergée'))
page('Brand-Colors.dc.html', 'Absinthe — couleurs', 1440, 1000, colors)

# ---------- 5. Typographie ----------
typo = header('04', 'Typographie') + '''
<div style="display: grid; grid-template-columns: 1.3fr 1fr; gap: 16px; padding: 40px 72px 0">
  <div class="card" style="padding: 32px; display: flex; flex-direction: column; gap: 18px">
    <div style="display: flex; align-items: baseline; gap: 12px"><span class="lbl" style="color: #b4e061">Principale</span><span style="font-weight: 600; font-size: 18px">Sora</span><span class="muted" style="font-size: 13px">Interface, titres, logotype · police CoreSys</span></div>
    <div style="display: flex; align-items: flex-end; gap: 32px"><span style="font-size: 180px; font-weight: 600; line-height: .85; letter-spacing: -.04em">Aa</span>
      <div style="display: flex; flex-direction: column; gap: 6px; font-size: 22px; padding-bottom: 8px"><span style="font-weight: 300">Light 300</span><span style="font-weight: 400">Regular 400</span><span style="font-weight: 500">Medium 500</span><span style="font-weight: 600">Semibold 600</span></div></div>
    <div style="font-size: 15px; color: #8e8e93; line-height: 1.6">ABCDEFGHIJKLMNOPQRSTUVWXYZ<br>abcdefghijklmnopqrstuvwxyz àâçéèêëîïôûù<br>0123456789 · ( ) [ ] { } → ⌘</div>
  </div>
  <div style="display: flex; flex-direction: column; gap: 16px">
    <div class="card" style="padding: 28px; display: flex; flex-direction: column; gap: 14px; flex: 1">
      <div style="display: flex; align-items: baseline; gap: 12px"><span class="lbl" style="color: #b4e061">Code</span><span class="mono" style="font-weight: 500; font-size: 17px">JetBrains Mono</span></div>
      <div class="mono" style="font-size: 15px; line-height: 1.75; white-space: pre; color: #f5f5f5"><span style="color: #6e6e74; font-style: italic">/// Une goutte à la fois.</span>
<span style="color: #c4a7ff">fn</span> <span style="color: #f5d77a">distill</span>(src: &amp;<span style="color: #7dd3fc">str</span>) -&gt; <span style="color: #7dd3fc">Result</span>&lt;<span style="color: #7dd3fc">Spirit</span>&gt; {
    src.<span style="color: #f5d77a">lines</span>().<span style="color: #f5d77a">filter</span>(|l| l != <span style="color: #a7e08a">""</span>)…
}</div>
      <span class="muted" style="font-size: 12.5px">Éditeur, terminal, valeurs techniques, chemins. Ligatures activées dans l'éditeur.</span>
    </div>
    <div class="card" style="padding: 28px; display: flex; flex-direction: column; gap: 12px">
      <div style="display: flex; align-items: baseline; gap: 12px"><span class="lbl" style="color: #b4e061">Accroche</span><span class="serif" style="font-size: 22px">Instrument Serif Italic</span></div>
      <span class="serif" style="font-size: 44px; line-height: 1; color: #e3f1cf">La fée verte du code.</span>
      <span class="muted" style="font-size: 12.5px">La touche Belle Époque. Marketing et accroches seulement, une ligne à la fois, jamais dans l'interface.</span>
    </div>
  </div>
</div>
<div style="padding: 40px 72px 0; display: flex; flex-direction: column; gap: 4px">
  <div class="lbl" style="margin-bottom: 10px">Hiérarchie</div>
  <div style="display: flex; align-items: baseline; gap: 32px; padding: 12px 0; border-top: 1px solid #1f1f1f"><span class="mono muted" style="width: 180px; font-size: 12px">Display · 72 / 600</span><span style="font-size: 56px; font-weight: 600; letter-spacing: -.03em; line-height: 1.05">Code, distillé.</span></div>
  <div style="display: flex; align-items: baseline; gap: 32px; padding: 12px 0; border-top: 1px solid #1f1f1f"><span class="mono muted" style="width: 180px; font-size: 12px">Titre · 24 / 600</span><span style="font-size: 24px; font-weight: 600">Détacher le terminal sur le second écran</span></div>
  <div style="display: flex; align-items: baseline; gap: 32px; padding: 12px 0; border-top: 1px solid #1f1f1f"><span class="mono muted" style="width: 180px; font-size: 12px">Corps · 13 / 400</span><span style="font-size: 13px; color: #d4d4d8">Le panneau garde sa session : le processus continue pendant le déplacement.</span></div>
  <div style="display: flex; align-items: baseline; gap: 32px; padding: 12px 0; border-top: 1px solid #1f1f1f"><span class="mono muted" style="width: 180px; font-size: 12px">Libellé · 11 / 500 caps</span><span class="lbl">Explorateur · Problèmes · Sessions</span></div>
</div>
'''
page('Brand-Type.dc.html', 'Absinthe — typographie', 1440, 1000, typo)

# ---------- 6. Langage graphique ----------
drops = ''.join('<svg viewBox="0 0 24 24" style="width: 26px; height: 26px; opacity: %s" aria-hidden="true"><path d="M12 3c-3 4-6 7.2-6 10.4a6 6 0 0 0 12 0C18 10.2 15 7 12 3Z" fill="#b4e061"/></svg>' % o for o in ('1', '.55', '.2'))
icons = ''.join('<span style="width: 52px; height: 52px; border-radius: 12px; border: 1px solid #1f1f1f; display: flex; align-items: center; justify-content: center"><svg viewBox="0 0 24 24" style="width: 22px; height: 22px; fill: none; stroke: #f5f5f5; stroke-width: 1.75; stroke-linecap: round; stroke-linejoin: round" aria-hidden="true">%s</svg></span>' % p for p in [
    '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/>',
    '<circle cx="6" cy="6" r="2.5"/><circle cx="6" cy="18" r="2.5"/><circle cx="18" cy="8" r="2.5"/><path d="M6 8.5v7M18 10.5a6 6 0 0 1-6 6H8.5"/>',
    '<path d="m5 17 6-6-6-6M12 19h7"/>',
    '<ellipse cx="12" cy="5" rx="8" ry="3"/><path d="M4 5v14c0 1.7 3.6 3 8 3s8-1.3 8-3V5"/>',
    '<path d="M12 3.5 13.9 9 19.5 11l-5.6 2L12 18.5 10.1 13 4.5 11l5.6-2Z"/>',
    '<rect x="2.5" y="3" width="19" height="7" rx="2"/><rect x="2.5" y="14" width="19" height="7" rx="2"/>'])

graphic = header('05', 'Langage graphique') + '''
<div style="display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 16px; padding: 40px 72px 0">
  <div class="card" style="overflow: hidden; display: flex; flex-direction: column">
    <div style="position: relative; height: 240px; background: #000">%s</div>
    <div style="padding: 18px 20px; display: flex; flex-direction: column; gap: 6px"><span style="font-weight: 600">Perforations</span><span class="muted" style="font-size: 13px; line-height: 1.55">La trame de la cuillère. Fonds de sections, splash, emballages. Quelques pour cent du texte, comme les Backdrops cscl-ui.</span></div>
  </div>
  <div class="card" style="overflow: hidden; display: flex; flex-direction: column">
    <div style="height: 240px; background: #000; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 22px">
      <div style="display: flex; gap: 14px; align-items: center">%s</div>
      <div style="width: 220px; height: 3px; border-radius: 99px; background: #1f1f1f; overflow: hidden"><div style="width: 62%%; height: 100%%; background: #b4e061"></div></div>
      <span class="mono" style="font-size: 12px; color: #8e8e93">Distillation de l'index · 62 %%</span>
    </div>
    <div style="padding: 18px 20px; display: flex; flex-direction: column; gap: 6px"><span style="font-weight: 600">La goutte</span><span class="muted" style="font-size: 13px; line-height: 1.55">Indicateur d'activité : trois gouttes qui tombent tour à tour. Utilisée pour l'indexation et le travail des agents.</span></div>
  </div>
  <div class="card" style="overflow: hidden; display: flex; flex-direction: column">
    <div style="height: 240px; background: linear-gradient(180deg, #b4e061 0%%, #cde89f 45%%, #e3f1cf 100%%); position: relative; overflow: hidden">
      <div style="position: absolute; inset: 0; background: radial-gradient(60%% 40%% at 30%% 70%%, rgba(244,250,234,.9), transparent), radial-gradient(50%% 35%% at 75%% 55%%, rgba(244,250,234,.7), transparent)"></div>
      <span class="serif" style="position: absolute; left: 22px; bottom: 18px; font-size: 34px; color: #1e2e10">la louche</span>
    </div>
    <div style="padding: 18px 20px; display: flex; flex-direction: column; gap: 6px"><span style="font-weight: 600">La louche</span><span class="muted" style="font-size: 13px; line-height: 1.55">Le seul dégradé autorisé : du vert clair au vert troublé. Visuels de lancement et couvertures, jamais dans l'interface.</span></div>
  </div>
</div>
<div style="display: grid; grid-template-columns: 1fr 1.6fr; gap: 16px; padding: 16px 72px 0">
  <div class="card" style="padding: 24px; display: flex; flex-direction: column; gap: 16px">
    <span style="font-weight: 600">Icônes</span>
    <div style="display: flex; gap: 10px; flex-wrap: wrap">%s</div>
    <span class="muted" style="font-size: 13px; line-height: 1.55">lucide, trait 1,75, bouts arrondis. 14 px dans les listes, 16 px dans les boutons, 24 px dans les états vides. En couleur de texte, le vert seulement pour un état.</span>
  </div>
  <div class="card" style="padding: 24px; display: flex; flex-direction: column; gap: 14px">
    <span style="font-weight: 600">Ton</span>
    <div style="display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 16px; font-size: 13px; line-height: 1.55">
      <div style="display: flex; flex-direction: column; gap: 8px"><span class="lbl" style="color: #b4e061">Nommer l'acte</span><span style="color: #f5f5f5">« Autoriser une fois »</span><span style="color: #8e8e93; text-decoration: line-through">« OK »</span></div>
      <div style="display: flex; flex-direction: column; gap: 8px"><span class="lbl" style="color: #b4e061">Dire ce qui se passe</span><span style="color: #f5f5f5">« Rien n'est modifié sans votre accord. »</span><span style="color: #8e8e93; text-decoration: line-through">« Optimisation magique ! »</span></div>
      <div style="display: flex; flex-direction: column; gap: 8px"><span class="lbl" style="color: #b4e061">Le clin d'œil, au bon endroit</span><span style="color: #f5f5f5">« Distillation de l'index… »</span><span style="color: #8e8e93">Au chargement, au lancement. Jamais dans une erreur.</span></div>
    </div>
    <span class="muted" style="font-size: 12.5px">Phrases courtes, vouvoiement, pas de point d'exclamation, pas d'emoji. Les petits libellés en capitales.</span>
  </div>
</div>
''' % (SLOTS % ('slg', '#1c1c1c', 'slg'), drops, icons)
page('Brand-Graphic.dc.html', 'Absinthe — langage graphique', 1440, 1000, graphic)

# ---------- 7. Applications ----------
apps = header('06', 'Applications') + '''
<div style="display: flex; gap: 16px; padding: 40px 72px 0">
  <div class="card" style="flex: 1; padding: 28px; display: flex; flex-direction: column; gap: 22px">
    <div class="lbl">Icône d'application</div>
    <div style="display: flex; align-items: flex-end; gap: 28px">
      <div style="display: flex; flex-direction: column; gap: 10px; align-items: center">%s<span class="muted" style="font-size: 11.5px">macOS · 180</span></div>
      <div style="display: flex; flex-direction: column; gap: 10px; align-items: center">%s<span class="muted" style="font-size: 11.5px">Windows · 128</span></div>
      <div style="display: flex; flex-direction: column; gap: 10px; align-items: center">%s<span class="muted" style="font-size: 11.5px">64</span></div>
      <div style="display: flex; flex-direction: column; gap: 10px; align-items: center">%s<span class="muted" style="font-size: 11.5px">Variante claire</span></div>
      <div style="display: flex; flex-direction: column; gap: 10px; align-items: center"><span style="width: 32px; height: 32px; border-radius: 7px; background: #0a0a0a; border: 1px solid #1f1f1f; display: inline-flex; align-items: center; justify-content: center">%s</span><span class="muted" style="font-size: 11.5px">32</span></div>
      <div style="display: flex; flex-direction: column; gap: 10px; align-items: center">%s<span class="muted" style="font-size: 11.5px">16 · favicon</span></div>
    </div>
    <div style="display: flex; align-items: center; gap: 8px; padding: 10px 14px; border-radius: 16px; background: rgba(255,255,255,.06); border: 1px solid #1f1f1f; width: fit-content">
      <span style="width: 44px; height: 44px; border-radius: 10px; background: #2a2a2e"></span><span style="width: 44px; height: 44px; border-radius: 10px; background: #2a2a2e"></span>%s<span style="width: 44px; height: 44px; border-radius: 10px; background: #2a2a2e"></span>
      <span class="muted" style="font-size: 11.5px; margin-left: 6px">Dans le Dock</span>
    </div>
  </div>
  <div class="card" style="width: 560px; flex-shrink: 0; overflow: hidden; display: flex; flex-direction: column">
    <div class="lbl" style="padding: 20px 24px 0">Écran de démarrage</div>
    <div style="margin: 16px 24px 24px; position: relative; flex: 1; min-height: 300px; border-radius: 12px; border: 1px solid #1f1f1f; background: #000; overflow: hidden; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 22px">
      %s
      <div style="position: relative">%s</div>
      <div style="position: relative; width: 180px; height: 2px; border-radius: 99px; background: #1f1f1f; overflow: hidden"><div style="width: 62%%; height: 100%%; background: #b4e061"></div></div>
      <span class="mono" style="position: relative; font-size: 11px; color: #8e8e93">Distillation de l'index…</span>
      <span class="mono" style="position: absolute; bottom: 12px; left: 14px; font-size: 10.5px; color: #4a4a4e">v0.1.0 · by coresys</span>
    </div>
  </div>
</div>
<div style="display: flex; gap: 16px; padding: 16px 72px 0">
  <div class="card" style="flex: 1; padding: 24px; display: flex; flex-direction: column; gap: 14px">
    <div class="lbl">Aperçu GitHub · 1280 × 640</div>
    <div style="position: relative; aspect-ratio: 2 / 1; border-radius: 10px; overflow: hidden; background: #000; border: 1px solid #1f1f1f">
      %s
      <div style="position: absolute; inset: 0; padding: 40px 44px; display: flex; flex-direction: column; justify-content: space-between">
        %s
        <div style="display: flex; flex-direction: column; gap: 10px"><span class="serif" style="font-size: 44px; line-height: 1; color: #e3f1cf">Code, distillé.</span><span style="font-size: 14px; color: #8e8e93">Rust · Tauri · Slint · Web · Agents</span></div>
      </div>
      <div style="position: absolute; right: -40px; bottom: -70px">%s</div>
    </div>
  </div>
  <div class="card" style="width: 420px; flex-shrink: 0; padding: 24px; display: flex; flex-direction: column; gap: 14px">
    <div class="lbl">Autocollants</div>
    <div style="flex: 1; display: flex; flex-wrap: wrap; align-items: center; justify-content: center; gap: 20px; background: #141414; border-radius: 10px; padding: 24px">
      <span style="width: 150px; height: 150px; border-radius: 999px; background: #1e2e10; border: 5px solid #f5f3ea; display: flex; align-items: center; justify-content: center; transform: rotate(-8deg)">%s</span>
      <span style="padding: 16px 22px; border-radius: 999px; background: #b4e061; border: 5px solid #f5f3ea; transform: rotate(5deg)">%s</span>
      <span class="mono" style="padding: 10px 16px; border-radius: 10px; background: #000; border: 4px solid #f5f3ea; color: #b4e061; font-size: 18px; font-weight: 500; transform: rotate(-3deg)">/// une goutte à la fois</span>
    </div>
  </div>
</div>
''' % (icon(180, 40), icon(128, 18), icon(64), icon(64, None, '#f5f3ea', '#e5e2d6', '#1e2e10', '#4f7a12'), mark_solid(24),
       '<span style="width: 16px; height: 16px; border-radius: 4px; background: #0a0a0a; border: 1px solid #1f1f1f; display: inline-flex; align-items: center; justify-content: center">%s</span>' % mark_solid(14),
       icon(56, 12),
       SLOTS % ('slp', '#0e0e0e', 'slp'), mark(96), SLOTS % ('sls', '#101010', 'sls'), lockup(34), mark(300, '#141414', '#1e2e10', label='Signe décoratif'),
       mark(84, '#e3f1cf', '#b4e061'), wordmark(34, '#1e2e10', '#1e2e10'))
page('Brand-Apps.dc.html', 'Absinthe — applications', 1440, 1040, apps)
print('ok')
