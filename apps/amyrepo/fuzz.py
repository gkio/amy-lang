#!/usr/bin/env python3
"""Makes small random workspaces and compares AmyRepo with Nx on each: targets, tasks, their order, and what random edits reach.

  fuzz.py <amyrepo program> <folder with node_modules/nx> [--from 1] [--count 20]

A seed always makes the same workspace. One where they differ stays, and its folder is printed."""
import json, os, random, shutil, subprocess, sys, tempfile

def option(name, usual): return int(sys.argv[sys.argv.index(name) + 1]) if name in sys.argv else usual

amyrepo, tools = os.path.realpath(sys.argv[1]), os.path.realpath(sys.argv[2])
targets = ['build', 'test', 'gen', 'serve', 'lint', 'pack']

def make(root, seed):
    pick = random.Random(seed)
    some = lambda chance: pick.random() < chance
    count = pick.randint(3, 12)
    names = [f'p{i}' for i in range(count)]
    folder = {name: f'{pick.choice(["apps", "libs", "libs/deep"])}/{name}' for name in names}
    def write(path, value):
        full = os.path.join(root, path)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        open(full, 'w').write(value if isinstance(value, str) else json.dumps(value, indent=2) + '\n')

    def after():
        target = pick.choice(targets)
        return pick.choice([
            lambda: f'^{target}', lambda: f'^{target}', lambda: target, lambda: f'{pick.choice(names)}:{target}',
            lambda: {'target': target, 'dependencies': True}, lambda: {'target': target, 'projects': pick.sample(names, 2)},
            lambda: {'target': target, 'projects': 'tag:' + pick.choice('ab')}, lambda: {'target': pick.choice(['*e*', 'b*', '*t']), 'dependencies': True},
            lambda: {'target': target, 'projects': ['*', '!' + pick.choice(names)]}, lambda: {'target': target},
        ])()
    def item():
        return pick.choice(['default', 'production', '^production', '^default', '{projectRoot}/src/**/*', '!{projectRoot}/**/*.test.ts', '{workspaceRoot}/shared.txt',
                            '{workspaceRoot}/tools/**/*', '^sources', 'sources', {'env': 'X'}, {'runtime': 'node -v'}, {'input': 'production', 'dependencies': True},
                            {'input': 'sources', 'projects': [pick.choice(names)]}, '{projectRoot}/{projectName}.txt', {'fileset': '{projectRoot}/README.md'}])
    def target(name):
        config = {}
        if some(.5): config['dependsOn'] = [after() for _ in range(pick.randint(0, 3))]
        if some(.6): config['inputs'] = [item() for _ in range(pick.randint(1, 4))]
        if some(.5): config['outputs'] = pick.sample(['{projectRoot}/dist', '{workspaceRoot}/dist/{projectRoot}', '{options.out}', '{projectRoot}/{options.sub}/x', '!{projectRoot}/dist/tmp', '{workspaceRoot}/dist/{projectName}'], pick.randint(1, 3))
        # What never ends cannot be kept, and a pattern can mean `serve`.
        if name not in ('serve', '') and some(.5): config['cache'] = some(.7)
        if name == 'serve' and some(.7): config['continuous'] = True
        if some(.3): config['configurations'] = {'production': {'out': 'dist/prod'}, 'ci': {}}
        if 'configurations' in config and some(.5): config['defaultConfiguration'] = pick.choice(['production', 'ci'])
        if some(.4): config['options'] = {'out': 'out/{projectName}', 'sub': 'inner'}
        if some(.1): config['parallelism'] = False
        return config

    write('package.json', {'name': 'top', 'private': True, 'workspaces': ['apps/*', 'libs/*', 'libs/deep/*'], 'devDependencies': {'nx': '24.0.7'}})
    write('package-lock.json', {'name': 'top', 'lockfileVersion': 3, 'packages': {'': {'name': 'top'}}})
    # Without `@nx/js` in the package.json, Nx does not read source files unless it is told to.
    settings = {'analytics': False, 'pluginsConfig': {'@nx/js': {'analyzeSourceFiles': True}}, 'namedInputs': {'default': ['{projectRoot}/**/*'] + (['{workspaceRoot}/shared.txt'] if some(.5) else []),
                                'production': ['default', '!{projectRoot}/**/*.test.ts'], 'sources': ['{projectRoot}/src/**/*']}, 'targetDefaults': {}}
    for name in targets:
        if some(.4): settings['targetDefaults'][name] = target(name)
    if some(.2): settings['targetDefaults']['nx:run-commands'] = target('')
    if some(.2): settings['targetDefaults']['*e*'] = target('')
    write('nx.json', settings)
    write('.gitignore', 'node_modules\n.nx\ndist\n')
    write('shared.txt', 'shared\n')
    write('tools/one/x.js', 'x\n')
    write('tsconfig.base.json', {'compilerOptions': {'strict': True, 'paths': {f'@x/{name}': [f'{folder[name]}/src/index.ts'] for name in names if some(.5)}}})
    paths = json.load(open(os.path.join(root, 'tsconfig.base.json')))['compilerOptions']['paths']
    for i, name in enumerate(names):
        others = [one for one in names if one != name]
        needs = pick.sample(others if some(.15) else names[:i], min(pick.randint(0, 3), i if i < len(others) else len(others))) if i else []
        at = folder[name]
        own = {one: {**({'executor': 'nx:run-commands', 'options': {'command': f'echo {one}'}} if some(.5) else {'command': f'echo {one}'}), **target(one)} for one in targets if some(.6)}
        for one in own.values():
            if 'command' in one: one.get('options', {}).pop('command', None)
            elif 'command' not in one.get('options', {}): one['options'] = {'command': 'echo', **one.get('options', {})}
        extra = {}
        if some(.5): extra['tags'] = pick.sample(['a', 'b', 'c'], pick.randint(1, 2))
        if some(.2): extra['namedInputs'] = {'production': ['{projectRoot}/src/**/*']}
        if some(.2) and others: extra['implicitDependencies'] = [pick.choice(others)]
        if some(.5):
            write(f'{at}/package.json', {'name': name, 'private': True, 'version': '1.0.0', 'scripts': {one: f'echo {one}' for one in own}, 'dependencies': {one: '*' for one in needs},
                                         'nx': {**extra, 'targets': {one: {key: value for key, value in config.items() if key not in ('executor', 'command')} for one, config in own.items()}}})
        else:
            write(f'{at}/project.json', {'name': name, **extra, 'targets': own})
        imports = [f"import '@x/{one}'\n" for one in needs if f'@x/{one}' in paths] + [f"import '{os.path.relpath(folder[one], at + '/src')}/src/index'\n" for one in needs if f'@x/{one}' not in paths and some(.5)]
        write(f'{at}/src/index.ts', ''.join(imports) + f'export const {name} = 1\n')
        write(f'{at}/src/index.test.ts', f"import './index'\n")
        write(f'{at}/README.md', f'# {name}\n')
        write(f'{at}/{name}.txt', 'text\n')
    os.symlink(os.path.join(tools, 'node_modules'), os.path.join(root, 'node_modules'))
    git = lambda *words: subprocess.run(['git', '-c', 'user.name=x', '-c', 'user.email=x@localhost', '-c', 'commit.gpgsign=false', '-c', 'core.hooksPath=/dev/null', *words], cwd=root, check=True, capture_output=True)
    git('init', '-q', '-b', 'main')
    git('add', '-A')
    git('commit', '-q', '-m', 'start')
    for _ in range(4):
        for _ in range(pick.randint(1, 2)):
            at = folder[pick.choice(names)]
            name = os.path.basename(at)
            path = pick.choice([f'{at}/src/index.ts', f'{at}/src/index.test.ts', f'{at}/README.md', f'{at}/{name}.txt', 'shared.txt', 'tools/one/x.js', f'{at}/src/new.ts', 'tools/new.md', 'package.json', 'tsconfig.base.json', 'package-lock.json', f'{at}/project.json', f'{at}/package.json', 'README.md'])
            full = os.path.join(root, path)
            if path.endswith('.json') and os.path.exists(full):
                value = json.load(open(full))
                if path == 'tsconfig.base.json' and value['compilerOptions'].get('paths') and some(.6): value['compilerOptions']['paths'][pick.choice(list(value['compilerOptions']['paths']))] += ['./nowhere.ts']
                elif path == 'package-lock.json': value['packages'][f'node_modules/q{pick.random()}'] = {'version': '1.0.0'}
                else: value['description'] = str(pick.random())
                write(path, value)
            elif path.endswith('.json'): continue
            elif os.path.exists(full) and path.endswith('index.test.ts') and some(.4): os.remove(full)
            else: open(full, 'a').write(f'// {pick.random()}\n')
        git('add', '-A')
        git('commit', '-q', '--allow-empty', '-m', 'edit')

different = 0
for seed in range(option('--from', 1), option('--from', 1) + option('--count', 20)):
    top = os.path.realpath(tempfile.mkdtemp(prefix=f'amyrepo-{seed}-'))
    root = os.path.join(top, 'workspace')
    os.mkdir(root)
    make(root, seed)
    done = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.realpath(__file__)), 'parity.py'), amyrepo, root, os.path.join(top, 'results'), '--targets', 'build,test,gen,serve,lint,pack', '--commits', '4'], capture_output=True, text=True)
    rows = [line for line in done.stdout.splitlines() if ' 0 only Nx' not in line or ' 0 only AmyRepo' not in line]
    if done.returncode == 0 and not rows: shutil.rmtree(top); print(seed, 'the same', flush=True); continue
    different += 1
    print(seed, top, done.stderr.strip()[-600:], flush=True)
    for row in rows: print('   ', row, flush=True)
sys.exit(1 if different else 0)
