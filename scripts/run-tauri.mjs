import { existsSync, readFileSync, readdirSync, rmSync } from 'node:fs'
import { delimiter, dirname, join } from 'node:path'
import { execFileSync, spawn } from 'node:child_process'

const isWindows = process.platform === 'win32'
const env = { ...process.env }

function normalizePath(value) {
  if (!value) return null
  const cleaned = value.trim().replace(/^"+|"+$/g, '')
  return cleaned.length > 0 ? cleaned : null
}

function dedupe(values) {
  return [...new Set(values.filter(Boolean))]
}

function splitPathList(value) {
  return value
    ? value
        .split(delimiter)
        .map((entry) => normalizePath(entry))
        .filter(Boolean)
    : []
}

function listDirs(path) {
  try {
    return readdirSync(path, { withFileTypes: true })
      .filter((entry) => entry.isDirectory())
      .map((entry) => entry.name)
  } catch {
    return []
  }
}

function sortVersionsDesc(values) {
  return [...values].sort((a, b) => b.localeCompare(a, undefined, { numeric: true }))
}

function commandOutput(command, args = []) {
  try {
    return execFileSync(command, args, { encoding: 'utf8' }).trim()
  } catch {
    return ''
  }
}

function commandExists(command, args = ['--version']) {
  try {
    execFileSync(command, args, { stdio: 'ignore' })
    return true
  } catch {
    return false
  }
}

function findVswherePath() {
  if (!isWindows) return null

  const explicit = normalizePath(env.VSWHERE_PATH)
  if (explicit && existsSync(explicit)) return explicit

  const roots = dedupe([
    normalizePath(env['ProgramFiles(x86)']),
    normalizePath(env.ProgramFiles),
    'C:\\Program Files (x86)',
    'C:\\Program Files',
  ])

  for (const root of roots) {
    const candidate = join(root, 'Microsoft Visual Studio', 'Installer', 'vswhere.exe')
    if (existsSync(candidate)) return candidate
  }

  for (const pathEntry of splitPathList(env.PATH)) {
    const candidate = join(pathEntry, 'vswhere.exe')
    if (existsSync(candidate)) return candidate
  }

  return null
}

function runVswhere(args) {
  const vswherePath = findVswherePath()
  if (!vswherePath) return null

  const output = commandOutput(vswherePath, args)
  return output.length > 0 ? output : null
}

function discoverVsInstallations() {
  if (!isWindows) return []

  const discovered = []
  const fromVswhereWithTools = runVswhere([
    '-products',
    '*',
    '-requires',
    'Microsoft.VisualStudio.Component.VC.Tools.x86.x64',
    '-property',
    'installationPath',
    '-format',
    'value',
  ])
  if (fromVswhereWithTools) {
    discovered.push(
      ...fromVswhereWithTools
        .split(/\r?\n/)
        .map((line) => normalizePath(line))
        .filter(Boolean),
    )
  }

  const fromVswhereAny = runVswhere([
    '-products',
    '*',
    '-property',
    'installationPath',
    '-format',
    'value',
  ])
  if (fromVswhereAny) {
    discovered.push(
      ...fromVswhereAny
        .split(/\r?\n/)
        .map((line) => normalizePath(line))
        .filter(Boolean),
    )
  }

  const roots = dedupe([
    normalizePath(env['ProgramFiles(x86)']),
    normalizePath(env.ProgramFiles),
    'C:\\Program Files (x86)',
    'C:\\Program Files',
  ])
  const years = ['2022', '2019', '2017']
  const editions = ['BuildTools', 'Community', 'Professional', 'Enterprise', 'Preview']

  for (const root of roots) {
    for (const year of years) {
      for (const edition of editions) {
        const candidate = join(root, 'Microsoft Visual Studio', year, edition)
        if (existsSync(candidate)) {
          discovered.push(candidate)
        }
      }
    }
  }

  const envInstall = normalizePath(env.VSINSTALLDIR)
  if (envInstall && existsSync(envInstall)) {
    discovered.push(envInstall)
  }

  return dedupe(discovered)
}

function resolveVsInstallationPath() {
  if (!isWindows) return null

  const installations = discoverVsInstallations()
  if (installations.length === 0) {
    return null
  }

  const withTools = installations.find((path) => existsSync(join(path, 'VC', 'Tools', 'MSVC')))
  return withTools ?? installations[0]
}

function discoverMsvcRoots(installationPath) {
  if (!isWindows) return []

  const roots = []
  const vcTools = normalizePath(env.VCToolsInstallDir)
  if (vcTools) {
    const msvcRoot = existsSync(join(vcTools, 'bin')) ? vcTools : join(vcTools, 'MSVC')
    roots.push(msvcRoot)
  }

  const vcInstall = normalizePath(env.VCINSTALLDIR)
  if (vcInstall) {
    roots.push(join(vcInstall, 'Tools', 'MSVC'))
  }

  if (installationPath) {
    roots.push(join(installationPath, 'VC', 'Tools', 'MSVC'))
  }

  for (const installPath of discoverVsInstallations()) {
    roots.push(join(installPath, 'VC', 'Tools', 'MSVC'))
  }

  return dedupe(roots).filter((path) => existsSync(path))
}

function resolveMsvcFromRoot(msvcRoot) {
  const isVersionDir = existsSync(join(msvcRoot, 'bin', 'Hostx64', 'x64'))
  const versionDirs = isVersionDir
    ? [msvcRoot]
    : sortVersionsDesc(listDirs(msvcRoot)).map((version) => join(msvcRoot, version))

  for (const versionDir of versionDirs) {
    const linkerPath = join(versionDir, 'bin', 'Hostx64', 'x64', 'link.exe')
    const libPath = join(versionDir, 'lib', 'x64')
    if (existsSync(linkerPath) || existsSync(libPath)) {
      return {
        linkerPath: existsSync(linkerPath) ? linkerPath : null,
        libPath: existsSync(libPath) ? libPath : null,
      }
    }
  }

  return { linkerPath: null, libPath: null }
}

function resolveMsvcTooling(installationPath) {
  if (!isWindows) {
    return { linkerPath: null, libPath: null }
  }

  const fromEnv = normalizePath(env.CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER)
  if (fromEnv && existsSync(fromEnv)) {
    return { linkerPath: fromEnv, libPath: null }
  }

  for (const msvcRoot of discoverMsvcRoots(installationPath)) {
    const resolved = resolveMsvcFromRoot(msvcRoot)
    if (resolved.linkerPath || resolved.libPath) {
      return resolved
    }
  }

  return { linkerPath: null, libPath: null }
}

function resolveWindowsSdkLibPaths() {
  if (!isWindows) return []

  const roots = []
  const sdkDir = normalizePath(env.WindowsSdkDir)
  if (sdkDir) {
    roots.push(join(sdkDir, 'Lib'))
  }

  for (const programFiles of dedupe([
    normalizePath(env['ProgramFiles(x86)']),
    normalizePath(env.ProgramFiles),
    'C:\\Program Files (x86)',
    'C:\\Program Files',
  ])) {
    roots.push(join(programFiles, 'Windows Kits', '10', 'Lib'))
  }

  const envVersion = normalizePath(env.WindowsSDKLibVersion)?.replace(/[\\/]+$/, '')

  for (const windowsKitLibRoot of dedupe(roots)) {
    if (!existsSync(windowsKitLibRoot)) {
      continue
    }

    const versions = sortVersionsDesc(listDirs(windowsKitLibRoot))
    const orderedVersions = dedupe([envVersion, ...versions].map((value) => normalizePath(value)))
    for (const version of orderedVersions) {
      const umPath = join(windowsKitLibRoot, version, 'um', 'x64')
      const ucrtPath = join(windowsKitLibRoot, version, 'ucrt', 'x64')
      if (existsSync(umPath) && existsSync(ucrtPath)) {
        return [umPath, ucrtPath]
      }
    }
  }

  return []
}

function resolveLibclangPath(installationPath) {
  const libclangFilenames = isWindows
    ? ['libclang.dll']
    : process.platform === 'darwin'
      ? ['libclang.dylib']
      : ['libclang.so', 'libclang.so.1']

  const candidates = []

  const envLibclang = normalizePath(env.LIBCLANG_PATH)
  if (envLibclang) {
    candidates.push(envLibclang)
  }

  for (const pathEntry of splitPathList(env.PATH)) {
    candidates.push(pathEntry)
  }

  if (isWindows) {
    if (installationPath) {
      candidates.push(join(installationPath, 'VC', 'Tools', 'Llvm', 'x64', 'bin'))
    }
    for (const installPath of discoverVsInstallations()) {
      candidates.push(join(installPath, 'VC', 'Tools', 'Llvm', 'x64', 'bin'))
    }

    candidates.push(join('C:\\Program Files', 'LLVM', 'bin'))
    candidates.push(join('C:\\Program Files (x86)', 'LLVM', 'bin'))
  } else {
    candidates.push(...splitPathList(env.LD_LIBRARY_PATH))
    candidates.push(...splitPathList(env.DYLD_LIBRARY_PATH))
    candidates.push('/usr/lib', '/usr/local/lib', '/usr/lib64', '/usr/lib/x86_64-linux-gnu')

    try {
      for (const entry of listDirs('/usr/lib')) {
        if (entry.startsWith('llvm-')) {
          candidates.push(join('/usr/lib', entry, 'lib'))
        }
      }
    } catch {}
  }

  for (const candidate of dedupe(candidates)) {
    for (const fileName of libclangFilenames) {
      if (existsSync(join(candidate, fileName))) {
        return candidate
      }
      if (candidate.toLowerCase().endsWith(fileName.toLowerCase()) && existsSync(candidate)) {
        return dirname(candidate)
      }
    }
  }

  return null
}

function resolveVisualStudioGenerator(installationPath) {
  if (!installationPath) return null
  if (installationPath.includes('\\2022\\')) return 'Visual Studio 17 2022'
  if (installationPath.includes('\\2019\\')) return 'Visual Studio 16 2019'
  if (installationPath.includes('\\2017\\')) return 'Visual Studio 15 2017'
  return null
}

function ensureWindowsCmakeOptimizationEnv(installationPath) {
  if (!isWindows) return

  const generator = normalizePath(env.CMAKE_GENERATOR) ?? resolveVisualStudioGenerator(installationPath)
  if (generator) {
    env.CMAKE_GENERATOR = generator
  }

  if (!normalizePath(env.CMAKE_GENERATOR_INSTANCE) && installationPath) {
    env.CMAKE_GENERATOR_INSTANCE = installationPath
  }

  if (!normalizePath(env.CMAKE_GENERATOR_PLATFORM)) {
    env.CMAKE_GENERATOR_PLATFORM = 'x64'
  }
}

function needsWhisperCacheReset(cachePath) {
  try {
    const cache = readFileSync(cachePath, 'utf8')
    const unoptimizedReleaseFlags = ' -nologo -MD -Brepro -W0'
    const cRelease = cache.match(/^CMAKE_C_FLAGS_RELEASE:STRING=(.*)$/m)?.[1] ?? ''
    const cxxRelease = cache.match(/^CMAKE_CXX_FLAGS_RELEASE:STRING=(.*)$/m)?.[1] ?? ''
    return cRelease.trim() === unoptimizedReleaseFlags.trim() || cxxRelease.trim() === unoptimizedReleaseFlags.trim()
  } catch {
    return false
  }
}

function refreshWhisperBuildCacheForWindowsPerformance() {
  if (!isWindows) return

  const targetRoot = join(process.cwd(), 'src-tauri', 'target')
  if (!existsSync(targetRoot)) return

  for (const profile of ['debug', 'release']) {
    const buildRoot = join(targetRoot, profile, 'build')
    if (!existsSync(buildRoot)) continue

    const whisperBuilds = listDirs(buildRoot).filter((name) => name.startsWith('whisper-rs-sys-'))
    for (const whisperBuild of whisperBuilds) {
      const buildDir = join(buildRoot, whisperBuild, 'out', 'build')
      const cachePath = join(buildDir, 'CMakeCache.txt')
      if (!existsSync(cachePath)) continue

      if (needsWhisperCacheReset(cachePath)) {
        try {
          rmSync(buildDir, { recursive: true, force: true, maxRetries: 6, retryDelay: 120 })
        } catch {}
      }
    }
  }
}

function fail(message) {
  console.error(message)
  process.exit(1)
}

const installationPath = resolveVsInstallationPath()
ensureWindowsCmakeOptimizationEnv(installationPath)
refreshWhisperBuildCacheForWindowsPerformance()
const { linkerPath: msvcLinker, libPath: msvcLibPath } = resolveMsvcTooling(installationPath)
const windowsSdkLibPaths = resolveWindowsSdkLibPaths()
const libclangPath = resolveLibclangPath(installationPath)

if (isWindows && !msvcLinker && !normalizePath(env.CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER)) {
  fail('Falta link.exe (MSVC). Instala Visual Studio C++ Build Tools y abre una terminal con entorno de compilacion de VS.')
}

if (isWindows && windowsSdkLibPaths.length === 0) {
  fail('No se encontraron rutas del Windows SDK (kernel32.lib). Instala Windows 10/11 SDK en Visual Studio Installer.')
}

if (isWindows && !commandExists('cmake')) {
  fail('No se encontro cmake en PATH. Instala CMake para compilar whisper-rs-sys.')
}

if (msvcLinker) {
  env.CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER = msvcLinker
}

const libPaths = [msvcLibPath, ...windowsSdkLibPaths].filter(Boolean)
if (libPaths.length > 0) {
  env.LIB = env.LIB ? `${libPaths.join(';')};${env.LIB}` : libPaths.join(';')
}

if (libclangPath) {
  env.LIBCLANG_PATH = libclangPath
} else if (isWindows) {
  fail('No se encontro libclang.dll. Instala LLVM o el componente Clang de Visual Studio y vuelve a intentar.')
}

const args = [...process.argv.slice(2)]
const localTauriCmd = join(
  process.cwd(),
  'node_modules',
  '.bin',
  isWindows ? 'tauri.cmd' : 'tauri',
)
if (!existsSync(localTauriCmd)) {
  fail('No se encontro el CLI local de Tauri. Ejecuta npm install para instalar dependencias del proyecto.')
}
const tauriCommand = localTauriCmd

const child = spawn(tauriCommand, args, {
  shell: true,
  stdio: 'inherit',
  env,
})

child.on('exit', (code, signal) => {
  if (signal) {
    process.kill(process.pid, signal)
    return
  }
  process.exit(code ?? 1)
})
