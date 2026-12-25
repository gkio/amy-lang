#!/usr/bin/env python3
"""Compares AmyRepo with the Nx that is installed in a workspace.

  parity.py <amyrepo program> <workspace> <folder for results> [--targets build,test,lint] [--commits 40]

Nx runs code of the workspace, so give it a copy that you trust, with its packages installed. What Nx says is kept in the folder
and not asked again. Only numbers are printed. Names and paths of the workspace go to `differences.json` in that folder."""
import collections, json, os, subprocess, sys

def option(name, usual):
    return sys.argv[sys.argv.index(name) + 1] if name in sys.argv else usual

amyrepo, workspace, results = (os.path.realpath(one) for one in sys.argv[1:4])
targets = option('--targets', 'build,test,lint')
quiet = dict(os.environ, NX_DAEMON='false', NX_NO_CLOUD='true', NX_TUI='false', NX_INTERACTIVE='false', CI='true')
differences = collections.defaultdict(list)
counts = collections.Counter()

def nx(words, name, read):
    """What Nx says, from the folder if it was asked before."""
    path = os.path.join(results, name)
    if not os.path.exists(path):
        os.makedirs(os.path.dirname(path), exist_ok=True)
        raw = path + '.raw.json'
        done = subprocess.run(['node_modules/.bin/nx', *words, *([f'--file={raw}'] if words[0] == 'graph' else [f'--graph={raw}'] if words[0] in ('run-many', 'affected') else [])],
                              cwd=workspace, env=quiet, capture_output=True, text=True)
        if done.returncode != 0: sys.exit(f'nx {words[0]} failed: {done.stderr[-2000:]}')
        value = read(json.load(open(raw)) if os.path.exists(raw) else json.loads(done.stdout))
        json.dump(value, open(path, 'w'))
        if os.path.exists(raw): os.remove(raw)
    return json.load(open(path))

def amy(*words):
    done = subprocess.run([amyrepo, *words, '--json', '--root', workspace], capture_output=True, text=True)
    if 'no project has a target' in done.stderr: return {'tasks': []}
    if not done.stdout: sys.exit(f'amyrepo {words} failed: {done.stderr[-2000:]}')
    return json.loads(done.stdout)

def compare(kind, name, theirs, ours):
    """Counts what is the same, and notes what only one of them has. `wider`: only AmyRepo has it. `missing`: only Nx."""
    counts[kind, 'same'] += len(theirs & ours)
    for word, only in (('missing', theirs - ours), ('wider', ours - theirs)):
        counts[kind, word] += len(only)
        if only: differences[f'{kind} {word}'].append([name, sorted(map(str, only))])

def settings(target):
    return json.dumps({key: value for key, value in target.items() if key != 'metadata'}, sort_keys=True)

graph = nx(['graph'], 'graph.json', lambda all: all)['graph']
mine = {one['name']: one for one in amy('graph')['projects']}
nodes = graph['nodes']
compare('projects', '', {(name, node['data']['root']) for name, node in nodes.items()}, {(name, one['root']) for name, one in mine.items()})
compare('tags', '', {(name, tag) for name, node in nodes.items() for tag in node['data'].get('tags', [])}, {(name, tag) for name, one in mine.items() for tag in one['tags']})
compare('edges', '', {(edge['source'], edge['target']) for edges in graph['dependencies'].values() for edge in edges}, {(name, need['project']) for name, one in mine.items() for need in one['needs']})
compare('targets', '', {(name, key, settings(value)) for name, node in nodes.items() for key, value in node['data'].get('targets', {}).items()},
        {(name, key, settings(value)) for name, one in mine.items() for key, value in one['targets'].items()})

def tasks_of(plan):
    tasks = plan['tasks']
    ends = lambda key, id: tuple(sorted(edge if isinstance(edge, str) else edge['id'] for edge in tasks[key].get(id, [])))
    return [[id, one['outputs'], one['cache'], one['parallelism'], one.get('continuous', False), ends('dependencies', id), ends('continuousDependencies', id)] for id, one in tasks['tasks'].items()]

def own_tasks(plan):
    return [[one['id'], one['outputs'], one['cache'], one['parallel'], one['continuous'], [need['task'] for need in one['needs'] if need['until'] == 'done'],
             [need['task'] for need in one['needs'] if need['until'] != 'done']] for one in plan['tasks']]

for target in [*targets.split(','), targets]:
    theirs, ours = nx(['run-many', '-t', target], f'run/{target}.json', tasks_of), own_tasks(amy('run', target, '--dry-run'))
    compare('tasks', target, *({json.dumps(one[:5]) for one in side} for side in (theirs, ours)))
    compare('order', target, *({(one[0], kind, to) for one in side for kind, list in (('after', one[5]), ('while', one[6])) for to in list} for side in (theirs, ours)))

commits = subprocess.run(['git', 'log', '--first-parent', '--format=%H', f'-{option("--commits", "40")}'], cwd=workspace, capture_output=True, text=True).stdout.split()
for commit in commits:
    if subprocess.run(['git', 'rev-parse', '--verify', '-q', f'{commit}~1'], cwd=workspace, capture_output=True).returncode != 0: continue
    ends = [f'--base={commit}~1', f'--head={commit}']
    projects = nx(['show', 'projects', '--affected', *ends, '--json'], f'affected/{commit}.json', lambda all: all)
    ours = amy('affected', *ends)
    compare('affected projects', commit, set(projects), {one['name'] for one in ours['projects']})
    chosen = nx(['affected', '-t', targets, *ends], f'affected-tasks/{targets}/{commit}.json', lambda plan: sorted(plan['tasks']['tasks']))
    plan = amy('affected', *ends, '--target', targets)
    compare('affected tasks', commit, set(chosen), {one['id'] for one in plan['tasks']})
    for one in plan['tasks']:
        if one['id'] not in chosen: differences['reasons for wider tasks'].append([commit, one['id'], one['why']])
    for one in ours['projects']:
        if one['name'] not in projects: differences['reasons for wider projects'].append([commit, one['name'], one['why']])

json.dump(differences, open(os.path.join(results, 'differences.json'), 'w'), indent=1)
for kind in dict.fromkeys(kind for kind, _ in counts):
    print(f'{kind:18} {counts[kind, "same"]:6} the same  {counts[kind, "missing"]:5} only Nx  {counts[kind, "wider"]:5} only AmyRepo')
sys.exit(1 if any(counts[kind, word] for kind, word in counts if word == 'missing') else 0)
