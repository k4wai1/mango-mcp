# Maintainer: mango-mcp contributors
pkgname=mcp-mango
pkgver=0.1.0
pkgrel=1
pkgdesc="MCP server for AI computer-use on MangoWC (Wayland)"
arch=('x86_64' 'aarch64')
url="https://github.com/k4wai1/mango-mcp"
license=('GPL-3.0-or-later')
depends=('glibc')
makedepends=('go')
# GitHub source tarball for the v0.1.0 tag. Replace SKIP with the real sha256
# (updpkgsums) once the tag exists.
source=("$pkgname-$pkgver.tar.gz::$url/archive/refs/tags/v$pkgver.tar.gz")
sha256sums=('SKIP')

build() {
  cd "$srcdir/mango-mcp-$pkgver/mcp-mango"
  export CGO_ENABLED=0
  go build -trimpath -buildvcs=false -ldflags "-s -w" -o mcp-mango .
}

package() {
  cd "$srcdir/mango-mcp-$pkgver"
  install -Dm755 mcp-mango/mcp-mango "$pkgdir/usr/bin/mcp-mango"
  install -Dm644 LICENSE "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
  install -Dm644 mango-agent-control.patch "$pkgdir/usr/share/$pkgname/mango-agent-control.patch"
  install -Dm644 README.md "$pkgdir/usr/share/doc/$pkgname/README.md"
  install -Dm644 README.es.md "$pkgdir/usr/share/doc/$pkgname/README.es.md"
}
