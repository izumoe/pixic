/**
 * Compile app.tsx into a standalone desktop binary at dist/pixic.
 *
 * Uses `@gpuix/solid/bun-plugin` for Solid's universal JSX transform, routes
 * `@gpuix/native` through its CJS entry so Bun embeds its `.node` addon, and
 * disables runtime `bunfig.toml` autoloading so the binary does not look for
 * `@gpuix/solid/preload` when launched from the repo root.
 */

import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import solidPlugin from '@gpuix/solid/bun-plugin'

const ROOT = path.dirname(fileURLToPath(import.meta.url))
const nativePkgDir = path.dirname(fileURLToPath(import.meta.resolve('@gpuix/native/package.json')))
const pkg = JSON.parse(fs.readFileSync(path.join(ROOT, 'package.json'), 'utf8')) as { version: string }
const version = pkg.version || '0.1.0'
const outfile = path.join(ROOT, 'dist', 'pixic')

const result = await Bun.build({
  entrypoints: [path.join(ROOT, 'app.tsx')],
  target: 'bun',
  plugins: [
    solidPlugin,
    {
      name: 'gpuix-native-cjs',
      setup(build) {
        build.onResolve({ filter: /^@gpuix\/native$/ }, () => ({
          path: path.join(nativePkgDir, 'index.cjs'),
        }))
      },
    },
  ],
  compile: {
    outfile,
    autoloadBunfig: false,
  },
  throw: false,
})

if (!result.success) {
  for (const log of result.logs) console.error(log)
  process.exit(1)
}

console.log('[build] wrote dist/pixic')

function runOrThrow(cmd: string[], cwd = ROOT) {
  const proc = Bun.spawnSync(cmd, { cwd, stdout: 'inherit', stderr: 'inherit' })
  if (proc.exitCode !== 0) {
    throw new Error(`Command failed (${proc.exitCode}): ${cmd.join(' ')}`)
  }
}

if (process.platform === 'darwin') {
  const appDir = path.join(ROOT, 'dist', 'pixic.app')
  const contentsDir = path.join(appDir, 'Contents')
  const macosDir = path.join(contentsDir, 'MacOS')
  const resourcesDir = path.join(contentsDir, 'Resources')

  fs.rmSync(appDir, { recursive: true, force: true })
  fs.mkdirSync(macosDir, { recursive: true })
  fs.mkdirSync(resourcesDir, { recursive: true })

  const appBinary = path.join(macosDir, 'pixic')
  fs.copyFileSync(outfile, appBinary)
  fs.chmodSync(appBinary, 0o755)

  const iconSrc = path.join(ROOT, 'assets', 'pixic.icns')
  if (fs.existsSync(iconSrc)) {
    fs.copyFileSync(iconSrc, path.join(resourcesDir, 'pixic.icns'))
  }

  const infoPlist = `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>pixic</string>
  <key>CFBundleExecutable</key>
  <string>pixic</string>
  <key>CFBundleIconFile</key>
  <string>pixic</string>
  <key>CFBundleIdentifier</key>
  <string>moe.izu.pixic</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>pixic</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${version}</string>
  <key>CFBundleVersion</key>
  <string>${version}</string>
  <key>LSMinimumSystemVersion</key>
  <string>13.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
`
  fs.writeFileSync(path.join(contentsDir, 'Info.plist'), infoPlist)

  runOrThrow(['codesign', '--force', '--deep', '--sign', '-', appDir])
  console.log('[build] packaged dist/pixic.app')

  if (process.argv.includes('--archive')) {
    const archivePath = path.join(ROOT, 'dist', `pixic-darwin-${process.arch}.zip`)
    fs.rmSync(archivePath, { force: true })
    runOrThrow(['ditto', '-c', '-k', '--sequesterRsrc', '--keepParent', appDir, archivePath])
    console.log(`[build] archived ${path.relative(ROOT, archivePath)}`)
  }
}
