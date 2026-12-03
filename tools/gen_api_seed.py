# Generates docs/api/seed.sql and docs/api/mock/*.json (sample data for the website).
import json, os, base64, struct, random, hashlib, uuid, gzip, sys
R = random.Random(49)
ROOT = sys.argv[1]
OUT = os.path.join(ROOT, 'docs/api')
MOCK = os.path.join(OUT, 'mock'); os.makedirs(MOCK, exist_ok=True)
U = lambda name: str(uuid.uuid5(uuid.NAMESPACE_URL, 'toki-seed/' + name))
DIFFS = ['easy', 'normal', 'hard', 'expert', 'ultra']
NOW = '2026-12-02T18:00:00Z'
def day(d, h=18, m=0): return f'2026-{d}T{h:02d}:{m:02d}:00Z'

# ---------------------------------------------------------------- players (fictional)
players = [
  ('vexa', 'Vexa', 'DE', 'ULTRA or nothing.'), ('nori', 'nori', 'JP', 'slides > taps'),
  ('kaito', 'Kaito', 'JP', ''), ('mira', 'Mira', 'FR', 'mapping at 3am'),
  ('juno', 'juno', 'US', 'drop survivor'), ('pixl', 'PIXL', 'PL', ''),
  ('sora', 'Sora', 'TR', 'I play with a controller'), ('ember', 'Ember', 'GB', ''),
  ('lumen', 'Lumen', 'RU', 'full combo hunter'), ('tide', 'tide', 'ES', ''),
  ('euphonia', 'Euphonia Team', None, 'Official account.'),
]
users = []
for i, (u, dn, c, bio) in enumerate(players):
    users.append(dict(id=U('user/' + u), username=u, displayName=dn, country=c, bio=bio,
                      image=f'/avatars/{u}.png', joinedAt=day(f'{(i % 9) + 3:02d}-{(i * 3) % 27 + 1:02d}', 12),
                      role='admin' if u == 'euphonia' else 'player', xp=0, level=1))
byname = {u['username']: u for u in users}
ref = lambda u: dict(id=u['id'], username=u['username'], displayName=u['displayName'], image=u['image'])

# ---------------------------------------------------------------- songs
d = os.path.join(ROOT, 'songs/nasko-definite')
sj = json.load(open(os.path.join(d, 'song.json')))
counts = {k: len(json.load(open(os.path.join(d, k + '.json')))['notes']) for k in DIFFS}
hashes = {k: hashlib.sha256(open(os.path.join(d, k + '.json'), 'rb').read()).hexdigest() for k in DIFFS}
songs = [dict(id=U('song/nasko-definite'), slug='nasko-definite', kind='official', title='Definite', artist='Nasko',
              bpm=150.0, durationMs=int(sj['duration'] * 1000), coverUrl='/api/downloads/songs/nasko-definite/cover.png',
              difficulties=DIFFS, plays=0, showcase=True, charter=None, genre='electronic', moods=['epic', 'energetic'],
              createdAt=day('11-28', 20), status='approved', license='CC-BY-3.0', credit=sj['credit'], source=sj['source'],
              noteCounts=counts, chartHash=hashes, ranked=True,
              download=dict(manifest='/api/downloads/songs/manifest.json', folder='nasko-definite',
                            base='/api/downloads/songs/nasko-definite/', files=[], package='/api/downloads/songs/levels/nasko-definite.toki'))]
# sample player maps (fictional titles, made-up charters)
pm = [('mira', 'Glass Hours', 'Mira', 128, 'electronic', ['dreamy'], 'approved'),
      ('nori', 'Paper Comet', 'nori', 174, 'drum and bass', ['fast', 'energetic'], 'approved'),
      ('juno', 'Late Bus Home', 'juno', 96, 'lo-fi', ['chill'], 'approved'),
      ('pixl', 'Neon Teeth', 'PIXL', 140, 'dubstep', ['dark', 'heavy'], 'approved'),
      ('sora', 'Afterglow Run', 'Sora', 160, 'electronic', ['uplifting'], 'pending')]
for i, (u, t, a, bpm, g, moods, st) in enumerate(pm):
    slug = f'{u}-' + t.lower().replace(' ', '-')
    n = {k: int(140 + bpm * (j + 1) * 0.9) for j, k in enumerate(DIFFS[:4])}
    songs.append(dict(id=U('song/' + slug), slug=slug, kind='player', title=t, artist=a, bpm=float(bpm),
                      durationMs=150000 + i * 17000, coverUrl=f'/covers/{slug}.png', difficulties=DIFFS[:4], plays=0,
                      showcase=False, charter=ref(byname[u]), genre=g, moods=moods, createdAt=day(f'11-{10 + i * 3:02d}', 21),
                      status=st, license='owned', credit=f'{a} (original)', source='', noteCounts=n,
                      chartHash={k: hashlib.sha256(f'{slug}/{k}'.encode()).hexdigest() for k in n}, ranked=False,
                      download=dict(manifest='', folder=slug, base=f'/api/downloads/player-songs/{slug}/', files=[],
                                    package=f'/api/downloads/player-songs/{slug}.toki')))
live_songs = [s for s in songs if s['status'] == 'approved']

# ---------------------------------------------------------------- runs + bests
def grade(acc, miss, ap):
    if acc >= 99.9 and ap: return 'SS'
    return 'S' if acc >= 95 else 'A' if acc >= 90 else 'B' if acc >= 80 else 'C' if acc >= 70 else 'D'
skill = {u['username']: s for u, s in zip(users, [0.985, 0.97, 0.965, 0.95, 0.93, 0.92, 0.9, 0.88, 0.975, 0.86, 0.0])}
runs, bests = [], {}
for u in users:
    sk = skill[u['username']]
    if sk == 0: continue
    for s in live_songs:
        for k in s['difficulties']:
            if k == 'ultra' and sk < 0.95: continue
            if R.random() < 0.25: continue
            for attempt in range(R.randint(1, 3)):
                n = s['noteCounts'][k]
                hard = DIFFS.index(k) * 0.012
                acc_t = max(0.6, min(1.0, R.gauss(sk - hard, 0.02)))
                miss = max(0, int(n * (1 - acc_t) * R.uniform(0.1, 0.4)))
                good = max(0, int(n * (1 - acc_t) * R.uniform(0.3, 0.6)))
                great = max(0, int(n * (1 - acc_t) * 2.2))
                if acc_t > 0.995: miss = good = 0; great = R.randint(0, 2)
                perfect = n - miss - good - great
                acc = round(100 * (perfect + great * 0.7 + good * 0.4) / n, 2)
                ap = great == good == miss == 0
                failed = acc < 62
                mods = R.choice([[], [], [], ['mr'], ['hd']]) if k in ('hard', 'expert', 'ultra') else []
                mult = {'hd': 1.06}.get(mods[0] if mods else '', 1.0)
                score = int((perfect * 300 + great * 200 + good * 100) * (1 + DIFFS.index(k) * 0.25) * 3.1 * mult)
                maxc = n if miss == 0 else int(n / (miss + 1) * R.uniform(1.0, 1.8))
                at = day(f'{R.choice(["11", "12"])}-{R.randint(1, 28) if True else 1:02d}', R.randint(10, 23), R.randint(0, 59))
                if at > NOW: at = day('12-01', R.randint(10, 23), R.randint(0, 59))
                r = dict(id=str(uuid.UUID(int=R.getrandbits(128), version=4)), user=u['username'], song=s['slug'], difficulty=k,
                         score=score, accuracy=acc, maxCombo=maxc, perfect=perfect, great=great, good=good, miss=miss,
                         failed=failed, grade='F' if failed else grade(acc, miss, ap), mods=mods, createdAt=at,
                         fullCombo=(miss == 0 and not failed), allPerfect=ap and not failed)
                runs.append(r); s['plays'] += 1
                key = (u['username'], s['slug'], k)
                if not failed and (key not in bests or bests[key]['score'] < score): bests[key] = r

def board(slug, k):
    es = sorted([b for (u, s, kk), b in bests.items() if s == slug and kk == k], key=lambda b: (-b['score'], b['createdAt']))
    return [dict(rank=i + 1, user=ref(byname[b['user']]), score=b['score'], accuracy=b['accuracy'], maxCombo=b['maxCombo'],
                 grade=b['grade'], fullCombo=b['fullCombo'], createdAt=b['createdAt'], mods=b['mods'], hasGhost=True) for i, b in enumerate(es)]

# rankings
rk = []
for u in users:
    mine = [b for (un, s, k), b in bests.items() if un == u['username']]
    if not mine: continue
    rk.append(dict(user=ref(u), totalScore=sum(b['score'] for b in mine), sRanks=sum(b['grade'] in ('S', 'SS') for b in mine),
                   fullCombos=sum(b['fullCombo'] for b in mine), songsPlayed=len({b['song'] for b in mine}),
                   avgAccuracy=round(sum(b['accuracy'] for b in mine) / len(mine), 2)))
rk.sort(key=lambda p: -p['totalScore'])
for i, p in enumerate(rk): p['rank'] = i + 1

# medals + xp
medals = []
for (un, s, k), b in bests.items():
    ms = ['clear'] + (['a'] if b['grade'] in ('A', 'S', 'SS') else []) + (['s'] if b['grade'] in ('S', 'SS') else []) \
         + (['fc'] if b['fullCombo'] else []) + (['ap'] if b['allPerfect'] else [])
    for m in ms: medals.append((un, s, k, m, b['id'], b['createdAt']))
for u in users:
    my = [r for r in runs if r['user'] == u['username']]
    xp = sum(int((r['perfect'] + r['great'] + r['good']) * (1 + DIFFS.index(r['difficulty']) * 0.5)) for r in my) \
         + 150 * sum(1 for m in medals if m[0] == u['username'])
    lvl, need, left = 1, 650, xp
    while left >= need: left -= need; lvl += 1; need = 500 + 150 * lvl
    u.update(xp=xp, level=lvl, xpIntoLevel=left, xpForNext=need)

# friendships
pairs = [('vexa', 'nori'), ('vexa', 'kaito'), ('vexa', 'lumen'), ('nori', 'mira'), ('mira', 'juno'), ('juno', 'pixl'),
         ('sora', 'ember'), ('lumen', 'kaito'), ('tide', 'vexa')]
pending = [('ember', 'vexa'), ('pixl', 'nori')]

# playlists
pls = [dict(id=U('pl/featured-start'), kind='featured', owner=None, title='Start here', description='The first songs to play.',
            isPublic=True, songs=[s['slug'] for s in live_songs][:4]),
       dict(id=U('pl/featured-fast'), kind='featured', owner=None, title='Fast hands', description='170+ BPM.',
            isPublic=True, songs=[s['slug'] for s in live_songs if s['bpm'] >= 150]),
       dict(id=U('pl/genre-electronic'), kind='genre', owner=None, title='Electronic', description='', isPublic=True,
            songs=[s['slug'] for s in live_songs if s['genre'] == 'electronic'])]
for u in ['vexa', 'nori', 'mira']:
    pls.append(dict(id=U('pl/fav/' + u), kind='favorites', owner=u, title='Favorites', description='', isPublic=False,
                    songs=R.sample([s['slug'] for s in live_songs], 3)))
pls.append(dict(id=U('pl/vexa/warmup'), kind='user', owner='vexa', title='warm-up', description='before ranked', isPublic=True,
                songs=['juno-late-bus-home', 'mira-glass-hours', 'nasko-definite']))
pls.append(dict(id=U('pl/nori/dnb'), kind='user', owner='nori', title='dnb only', description='', isPublic=True,
                songs=['nori-paper-comet', 'pixl-neon-teeth']))
sbyslug = {s['slug']: s for s in songs}
def pl_json(p):
    o = byname.get(p['owner']) if p['owner'] else byname['euphonia']
    return dict(id=p['id'], kind=p['kind'], title=p['title'], description=p['description'], songCount=len(p['songs']),
                covers=[sbyslug[x]['coverUrl'] for x in p['songs'][:4]], isPublic=p['isPublic'], owner=ref(o),
                url=f'/playlists/{p["id"]}', followers=R.randint(0, 40) if p['isPublic'] else 0)

# seasons, challenges, events
season = dict(id='s1', number=1, name='Season 1: Aioli', state='live', startsAt=day('12-01', 0), endsAt='2027-02-28T23:59:59Z',
              rewards=[dict(division='gold', item='paddle.gilded'), dict(division='diamond', item='trail.prism'),
                       dict(division='toki', item='title.season1_toki')])
pool = [('nasko-definite', ['hard', 'expert', 'ultra']), ('nori-paper-comet', ['hard', 'expert']),
        ('mira-glass-hours', ['expert']), ('pixl-neon-teeth', ['expert'])]
def division(r): return 'toki' if r >= 9000 else 'diamond' if r >= 7500 else 'platinum' if r >= 6000 else 'gold' if r >= 4500 else 'silver' if r >= 3000 else 'bronze'
standings = []
for p in rk:
    un = p['user']['username']
    perf = sorted([b['accuracy'] ** 2 / 100 * (1 + DIFFS.index(k) * 0.35) * 10 for (u, s, k), b in bests.items()
                   if u == un and any(s == ps and k in pk for ps, pk in pool)], reverse=True)
    rating = round(sum(v * 0.95 ** i for i, v in enumerate(perf[:20])) * 12, 2)
    standings.append(dict(user=p['user'], rating=rating, division=division(rating), played=len(perf), peakRating=round(rating * 1.03, 2)))
standings.sort(key=lambda s: -s['rating'])
for i, s in enumerate(standings): s['rank'] = i + 1
challenge = dict(id='2026-w49', song='nasko-definite', difficulty='expert', mods=['hd'], startsAt=day('11-30', 0), endsAt='2026-12-07T00:00:00Z')
events = [dict(id='marathon-1', kind='marathon', title='Marathon #1: Night Drive', description='40 minutes of CC BY electronic, '
               '90-second cuts, rewinds between them, getting harder and louder. Best 5 win.', state='upcoming',
               startsAt='2027-01-09T18:00:00Z', endsAt='2027-01-11T18:00:00Z', durationSeconds=2400, genre='electronic',
               mood='night', attempts=3, winners=5, cover='/events/marathon-1.png', entrants=0)]
setlist = [dict(index=i, song=None, title=f'Track {i + 1}', artist='(revealed at start)', license='CC-BY-4.0', start=i * 90.0,
                length=90.0, difficulty=round(1 + 2 * i / 25, 2), transition=['cut', 'rewind', 'riser', 'drop'][i % 4]) for i in range(26)]

# ---------------------------------------------------------------- ghost (real Definite HARD chart, simulated player)
chart = json.load(open(os.path.join(d, 'hard.json')))['notes']
top = board('nasko-definite', 'hard')[0]
rate, dur = 60, sj['duration']
xs = []; ni = 0; pos = 0.0
for i in range(int(dur * rate)):
    t = i / rate
    while ni < len(chart) and chart[ni]['t'] < t - 0.05: ni += 1
    target = chart[ni]['x'] if ni < len(chart) else 0.0
    pos += (target - pos) * 0.22 + R.gauss(0, 0.004)
    pos = max(-1, min(1, pos)); xs.append(int(pos * 32767))
deltas = [xs[0]] + [xs[i] - xs[i - 1] for i in range(1, len(xs))]
paddle = base64.b64encode(struct.pack(f'<{len(deltas)}h', *deltas)).decode()
tb = bests[(top['user']['username'], 'nasko-definite', 'hard')]
j = ['3'] * tb['perfect'] + ['2'] * tb['great'] + ['1'] * tb['good'] + ['0'] * tb['miss']
j = j[:len(chart)] + ['3'] * (len(chart) - len(j)); R.shuffle(j)
offs = [0 if x == '0' else max(-127, min(127, int(R.gauss(0, {'3': 9, '2': 28, '1': 55}[x])))) for x in j]
notes = base64.b64encode(bytes(int(x) for x in j) + struct.pack(f'<{len(offs)}b', *offs)).decode()
ghost = dict(v=1, song='nasko-definite', difficulty='hard', chartHash=hashes['hard'], gameVersion='0.5.0', mods=tb['mods'],
             rate=rate, duration=dur, offsetMs=-12, paddle=paddle,
             smash=[round(n['t'], 3) for n in chart if n.get('kind') == 'smash'],
             notes=notes, result={k: tb[k] for k in ('score', 'accuracy', 'maxCombo', 'perfect', 'great', 'good', 'miss')})

# ---------------------------------------------------------------- mock responses
def song_json(s):
    return {k: s[k] for k in ('id', 'slug', 'kind', 'title', 'artist', 'bpm', 'durationMs', 'coverUrl', 'difficulties', 'plays',
                              'showcase', 'charter', 'download', 'genre', 'moods', 'createdAt', 'status', 'license', 'ranked')}
def W(name, obj): json.dump(obj, open(os.path.join(MOCK, name), 'w'), indent=2, ensure_ascii=False)
W('songs.json', dict(songs=[song_json(s) for s in live_songs]))
def attributes(notes, dur):
    ts = sorted(n['t'] for n in notes)
    nps = len(ts) / dur
    peak, j = 0, 0
    for i in range(len(ts)):
        while ts[i] - ts[j] > 4.0: j += 1
        peak = max(peak, i - j + 1)
    peak /= 4.0
    busy = sum(1 for k in range(int(dur // 4)) if sum(1 for t in ts if k * 4 <= t < k * 4 + 4) / 4.0 >= nps)
    kinds = {}
    for n in notes: kinds[n.get('kind', 'tap')] = kinds.get(n.get('kind', 'tap'), 0) + 1
    return dict(notes=len(ts), notesPerSecond=round(nps, 2), peakNotesPerSecond=round(peak, 2), density=round(min(1, nps / 6), 2),
                burst=round(min(1, peak / 10), 2), tech=round(1 - kinds.get('tap', 0) / len(ts), 2),
                stamina=round(busy / max(1, int(dur // 4)), 2), kinds=kinds)
attrs = {k: attributes(json.load(open(os.path.join(d, k + '.json')))['notes'], sj['duration']) for k in DIFFS}
W('song.nasko-definite.json', dict(song=song_json(songs[0]), credit=sj['credit'], source=sj['source'], license='CC-BY-3.0',
                                   noteCounts=counts, previewUrl='/api/downloads/songs/nasko-definite/preview.ogg',
                                   previewStart=sj.get('preview_start', 0),
                                   summary='Definite by Nasko came to Euphonia on November 28, 2026 with its own hand-made world, licensed under CC BY 3.0.',
                                   colors=dict(accent='#e38384', dark='#150809', light='#ffaea3'), attributes=attrs))
b = board('nasko-definite', 'hard')
W('leaderboard.nasko-definite.hard.json', dict(total=len(b), me=dict(rank=b[2]['rank'], score=b[2]['score']), entries=b))
W('rankings.json', dict(players=rk, me=rk[0], total=len(rk)))
vx = byname['vexa']; vr = next(p for p in rk if p['user']['username'] == 'vexa')
myb = sorted([x for (u, s, k), x in bests.items() if u == 'vexa'], key=lambda x: x['createdAt'], reverse=True)
mc = {m: sum(1 for x in medals if x[0] == 'vexa' and x[3] == m) for m in ('clear', 'a', 's', 'fc', 'ap')}
total_slots = sum(len(s['difficulties']) for s in live_songs) * 5
W('player.vexa.json', dict(player=dict(username='vexa', displayName=vx['displayName'], image=vx['image'], bio=vx['bio'],
    joinedAt=vx['joinedAt'], favoriteSong=song_json(songs[0]), country=vx['country'], level=vx['level'], xp=vx['xp'],
    title='DROP SURVIVOR', medals=mc,
    stats=dict(globalRank=vr['rank'], totalScore=vr['totalScore'], sRanks=vr['sRanks'], fullCombos=vr['fullCombos'],
               songsPlayed=vr['songsPlayed'], avgAccuracy=vr['avgAccuracy'], allPerfects=sum(x['allPerfect'] for x in myb),
               clears=len(myb), playTimeSeconds=sum(sbyslug[r['song']]['durationMs'] for r in runs if r['user'] == 'vexa') // 1000),
    friendCount=sum('vexa' in p for p in pairs),
    recentClears=[dict(song=dict(id=sbyslug[x['song']]['id'], slug=x['song'], title=sbyslug[x['song']]['title'], coverUrl=sbyslug[x['song']]['coverUrl']),
                       difficulty=x['difficulty'], score=x['score'], grade=x['grade'], fullCombo=x['fullCombo'], at=x['createdAt']) for x in myb[:6]],
    maps=[], season=next(s for s in standings if s['user']['username'] == 'vexa')),
    relationship=dict(state='friends', friendshipId=U('fr/vexa-nori'))))
W('player.vexa.medals.json', dict(completion=round(100 * sum(mc.values()) / total_slots, 1), counts=mc,
    medals=[dict(song=s, difficulty=k, earned=[m[3] for m in medals if m[0] == 'vexa' and m[1] == s and m[2] == k],
                 at=bests[('vexa', s, k)]['createdAt']) for (u, s, k) in bests if u == 'vexa']))
W('me.progress.json', dict(xp=vx['xp'], level=vx['level'], xpIntoLevel=vx['xpIntoLevel'], xpForNext=vx['xpForNext'],
    unlocked=['paddle.neon', 'paddle.glass', 'trail.spark', 'ball.comet', 'hitsound.crisp', 'title.drop_survivor'], title='DROP SURVIVOR'))
fl = []
for a, c in pairs:
    if 'vexa' in (a, c):
        o = byname[c if a == 'vexa' else a]
        last = max((r for r in runs if r['user'] == o['username']), key=lambda r: r['createdAt'])
        fl.append(dict(id=U(f'fr/{a}-{c}'), username=o['username'], displayName=o['displayName'], image=o['image'],
                       online=R.random() < 0.4, lastPlayed=dict(at=last['createdAt'], song=dict(id=sbyslug[last['song']]['id'],
                       title=sbyslug[last['song']]['title'], slug=last['song'], coverUrl=sbyslug[last['song']]['coverUrl']), score=last['score'])))
W('friends.json', dict(friends=fl, incoming=[dict(id=U('fr/ember-vexa'), createdAt=day('12-01', 21), from_=None)], outgoing=[]))
fj = json.load(open(os.path.join(MOCK, 'friends.json'))); fj['incoming'] = [dict(id=U('fr/ember-vexa'), createdAt=day('12-01', 21), **{'from': ref(byname['ember'])})]; W('friends.json', fj)
feed = []
for r in sorted(runs, key=lambda r: r['createdAt'], reverse=True):
    if r['user'] in [f['username'] for f in fl] and not r['failed']:
        mine = bests.get(('vexa', r['song'], r['difficulty']))
        feed.append(dict(user=ref(byname[r['user']]), song=dict(id=sbyslug[r['song']]['id'], title=sbyslug[r['song']]['title'],
                    slug=r['song'], coverUrl=sbyslug[r['song']]['coverUrl']), difficulty=r['difficulty'], score=r['score'],
                    grade=r['grade'], fullCombo=r['fullCombo'], createdAt=r['createdAt'],
                    beatMeBy=(r['score'] - mine['score']) if mine and r['score'] > mine['score'] else None))
    if len(feed) >= 15: break
W('friends.feed.json', dict(feed=feed))
W('playlists.json', dict(playlists=[pl_json(p) for p in pls if p['isPublic'] or p['owner'] == 'vexa']))
W('playlist.vexa-warmup.json', dict(playlist=pl_json(pls[-2]), songs=[song_json(sbyslug[x]) for x in pls[-2]['songs']]))
W('seasons.json', dict(seasons=[season]))
W('season.s1.json', dict(season=season, pool=[dict(song=song_json(sbyslug[s]), difficulties=k) for s, k in pool],
                         me=next(s for s in standings if s['user']['username'] == 'vexa')))
W('season.s1.standings.json', dict(total=len(standings), me=next(s for s in standings if s['user']['username'] == 'vexa'), entries=standings))
cb = sorted([x for (u, s, k), x in bests.items() if s == 'nasko-definite' and k == 'expert'], key=lambda x: -x['score'])
W('challenges.json', dict(challenges=[dict(id=challenge['id'], song=song_json(songs[0]), difficulty='expert', mods=['hd'],
    startsAt=challenge['startsAt'], endsAt=challenge['endsAt'], me=dict(rank=2, score=cb[1]['score']) if len(cb) > 1 else None,
    top=[dict(rank=i + 1, user=ref(byname[x['user']]), score=x['score']) for i, x in enumerate(cb[:5])])]))
W('events.json', dict(events=events))
W('event.marathon-1.json', dict(event=events[0], setList=setlist, me=None))
W('ghost.nasko-definite.hard.top.json', dict(user=top['user'], rank=1, createdAt=top['createdAt'], ghost=ghost))
W('ghosts.nasko-definite.hard.list.json', dict(ghosts=[dict(user=e['user'], rank=e['rank'], score=e['score'], accuracy=e['accuracy'],
    mods=e['mods'], friend=e['user']['username'] in ('nori', 'kaito', 'lumen', 'tide'), outdated=False) for e in b]))
W('score.result.json', dict(grade='S', newBest=True, best=b[0]['score'], rank=1, previousRank=3,
    xp=dict(gained=1240, total=vx['xp'], level=vx['level'], levelUp=False, unlocked=[]), medals=['s', 'fc'],
    rating=dict(before=7432.1, after=7518.4, division='diamond')))
W('game.updates.json', dict(updateAvailable=True, latest=dict(version='0.4.4', tag='v0.4.4', name='Toki 0.4.4',
    notes='Into the level without a loading card, PERFECT SECTION, up next, PLAY ALL…', prerelease=False, publishedAt=day('12-02', 12)),
    download=dict(url='/api/downloads/releases/v0.4.4/Toki-0.4.4-windows.zip', name='Toki-0.4.4-windows.zip', size=0, sha256='')))
W('releases.json', dict(releases=[dict(version=v, codename=None, publishedAt=t, notes=f'See CHANGELOG.md, {v}', assets=[])
    for v, t in [('0.4.4', day('12-02', 12)), ('0.4.3', day('12-01', 20)), ('0.4.2', day('11-27', 19))]]))
W('me.json', dict(user=dict(id=vx['id'], username='vexa', displayName='Vexa', image=vx['image'], friendCode='7F3KQ2XA', level=vx['level'], title='DROP SURVIVOR')))
W('login.json', dict(token='tk_sample_not_a_real_token', user=dict(id=vx['id'], username='vexa', displayName='Vexa', image=vx['image'], friendCode='7F3KQ2XA')))
W('error.json', dict(error='not_found', message='No song with that id.'))

# ---------------------------------------------------------------- seed.sql
q = lambda v: 'null' if v is None else ("'" + str(v).replace("'", "''") + "'")
arr = lambda xs: "'{" + ','.join('"' + x + '"' for x in xs) + "}'"
L = ['-- Sample data for a fresh database (generated by tools/gen_api_seed.py). Players, player maps',
     '-- and scores are made up; Definite is the real official song (real note counts and chart hashes).',
     'begin;', '']
for u in users:
    L.append(f"insert into users (id, username, display_name, bio, image, country, role, xp, level, created_at) values "
             f"({q(u['id'])}, {q(u['username'])}, {q(u['displayName'])}, {q(u['bio'] or None)}, {q(u['image'])}, {q(u['country'])}, "
             f"{q(u['role'])}, {u['xp']}, {u['level']}, {q(u['joinedAt'])});")
L.append('')
for s in songs:
    ch = byname[s['charter']['username']]['id'] if s['charter'] else None
    L.append(f"insert into songs (id, slug, kind, title, artist, bpm, duration_ms, cover_url, genre, moods, credit, source_url, license, "
             f"showcase, charter_id, package_url, folder, status, rights_confirmed, plays, created_at) values ({q(s['id'])}, {q(s['slug'])}, "
             f"{q(s['kind'])}, {q(s['title'])}, {q(s['artist'])}, {s['bpm']}, {s['durationMs']}, {q(s['coverUrl'])}, {q(s['genre'])}, "
             f"{arr(s['moods'])}, {q(s['credit'])}, {q(s['source'] or None)}, {q(s['license'])}, {str(s['showcase']).lower()}, {q(ch)}, "
             f"{q(s['download']['package'])}, {q(s['download']['folder'])}, {q(s['status'])}, true, {s['plays']}, {q(s['createdAt'])});")
    for k, n in s['noteCounts'].items():
        L.append(f"insert into charts (song_id, difficulty, note_count, max_score, chart_hash, level) values ({q(s['id'])}, {q(k)}, {n}, "
                 f"{int(n * 300 * (1 + DIFFS.index(k) * 0.25) * 3.1)}, {q(s['chartHash'][k])}, {1.5 + DIFFS.index(k) * 1.6:.1f});")
L.append("update users set favorite_song = (select id from songs where slug = 'nasko-definite') where username = 'vexa';")
L.append('')
sid = {s['slug']: s['id'] for s in songs}
for r in runs:
    L.append(f"insert into runs (id, user_id, song_id, difficulty, score, accuracy, max_combo, perfect, great, good, miss, failed, grade, mods, "
             f"game_version, platform, created_at) values ({q(r['id'])}, {q(byname[r['user']]['id'])}, {q(sid[r['song']])}, {q(r['difficulty'])}, "
             f"{r['score']}, {r['accuracy']}, {r['maxCombo']}, {r['perfect']}, {r['great']}, {r['good']}, {r['miss']}, {str(r['failed']).lower()}, "
             f"{q(r['grade'])}, {arr(r['mods'])}, '0.4.4', {q(R.choice(['windows', 'macos', 'windows', 'linux']))}, {q(r['createdAt'])});")
L.append('')
for (un, s, k), r in bests.items():
    L.append(f"insert into bests (user_id, song_id, difficulty, run_id, score, accuracy, grade, full_combo, max_combo, mods, at) values "
             f"({q(byname[un]['id'])}, {q(sid[s])}, {q(k)}, {q(r['id'])}, {r['score']}, {r['accuracy']}, {q(r['grade'])}, "
             f"{str(r['fullCombo']).lower()}, {r['maxCombo']}, {arr(r['mods'])}, {q(r['createdAt'])});")
    L.append(f"insert into ghosts (user_id, song_id, difficulty, run_id, chart_hash, storage_key, size) values ({q(byname[un]['id'])}, "
             f"{q(sid[s])}, {q(k)}, {q(r['id'])}, {q(sbyslug[s]['chartHash'][k])}, {q(f'ghosts/{sid[s]}/{k}/{byname[un][chr(105)+chr(100)]}.json.gz')}, 7000);")
L.append('')
for un, s, k, m, rid, at in medals:
    L.append(f"insert into medals (user_id, song_id, difficulty, medal, run_id, earned_at) values ({q(byname[un]['id'])}, {q(sid[s])}, {q(k)}, {q(m)}, {q(rid)}, {q(at)});")
L.append('')
for a, c in pairs:
    L.append(f"insert into friendships (id, requester, addressee, accepted_at) values ({q(U(f'fr/{a}-{c}'))}, {q(byname[a]['id'])}, {q(byname[c]['id'])}, now());")
for a, c in pending:
    L.append(f"insert into friendships (id, requester, addressee) values ({q(U(f'fr/{a}-{c}'))}, {q(byname[a]['id'])}, {q(byname[c]['id'])});")
L.append('')
for p in pls:
    L.append(f"insert into playlists (id, owner_id, kind, title, description, is_public) values ({q(p['id'])}, "
             f"{q(byname[p['owner']]['id'] if p['owner'] else None)}, {q(p['kind'])}, {q(p['title'])}, {q(p['description'])}, {str(p['isPublic']).lower()});")
    for i, x in enumerate(p['songs']):
        L.append(f"insert into playlist_songs (playlist_id, song_id, position) values ({q(p['id'])}, {q(sid[x])}, {i});")
L.append(f"insert into playlist_follows (playlist_id, user_id) values ({q(U('pl/vexa/warmup'))}, {q(byname['nori']['id'])}), ({q(U('pl/vexa/warmup'))}, {q(byname['mira']['id'])});")
L.append('')
L.append(f"insert into seasons (id, number, name, starts_at, ends_at, rewards) values ('s1', 1, {q(season['name'])}, {q(season['startsAt'])}, {q(season['endsAt'])}, {q(json.dumps(season['rewards']))});")
for s, ks in pool:
    for k in ks: L.append(f"insert into season_pool (season_id, song_id, difficulty) values ('s1', {q(sid[s])}, {q(k)});")
for s in standings:
    L.append(f"insert into season_standings (season_id, user_id, rating, peak_rating, division, played) values ('s1', {q(s['user']['id'])}, {s['rating']}, {s['peakRating']}, {q(s['division'])}, {s['played']});")
L.append(f"insert into challenges (id, song_id, difficulty, mods, starts_at, ends_at) values ({q(challenge['id'])}, {q(sid['nasko-definite'])}, 'expert', '{{hd}}', {q(challenge['startsAt'])}, {q(challenge['endsAt'])});")
e = events[0]
L.append(f"insert into events (id, kind, title, description, genre, mood, starts_at, ends_at, duration_s, attempts, winners, cover) values ("
         f"{q(e['id'])}, 'marathon', {q(e['title'])}, {q(e['description'])}, 'electronic', 'night', {q(e['startsAt'])}, {q(e['endsAt'])}, 2400, 3, 5, {q(e['cover'])});")
for x in setlist:
    L.append(f"insert into event_segments (event_id, index, title, artist, license, start_s, length_s, difficulty, transition) values "
             f"('marathon-1', {x['index']}, {q(x['title'])}, {q(x['artist'])}, {q(x['license'])}, {x['start']}, {x['length']}, {x['difficulty']}, {q(x['transition'])});")
L.append('')
for v, t in [('0.4.2', day('11-27', 19)), ('0.4.3', day('12-01', 20)), ('0.4.4', day('12-02', 12))]:
    L.append(f"insert into releases (version, notes, published_at) values ({q(v)}, 'See CHANGELOG.md', {q(t)});")
L += ['', 'refresh materialized view rankings;', 'commit;', '']
open(os.path.join(OUT, 'seed.sql'), 'w').write('\n'.join(L))
print(len(users), 'users', len(songs), 'songs', len(runs), 'runs', len(bests), 'bests', len(medals), 'medals', 'ghost bytes', len(json.dumps(ghost)), 'gz', len(gzip.compress(json.dumps(ghost).encode())))
