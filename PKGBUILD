# Maintainer: mango-mcp contributors
pkgname=mcp-mango
pkgver=1.00.0.19.6
pkgrel=1
pkgdesc="MCP server for AI computer-use on MangoWC (Wayland)"
arch=('x86_64' 'aarch64')
url="https://github.com/k4wai1/mango-mcp"
license=('GPL-3.0-or-later')
depends=('glibc')
makedepends=('go' 'git')
# Build from the release tag. A git source has no self-referential tarball
# hash: the tag is created from this commit, so sha256sums stays SKIP.
source=("$pkgname::git+$url.git#tag=v$pkgver")
sha256sums=('SKIP')

build() {
  cd "$srcdir/$pkgname/mcp-mango"
  export CGO_ENABLED=0
  go build -trimpath -buildvcs=true -ldflags "-s -w" -o mcp-mango .
}

package() {
  cd "$srcdir/$pkgname"
  install -Dm755 mcp-mango/mcp-mango "$pkgdir/usr/bin/mcp-mango"
  install -Dm644 LICENSE "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
  install -Dm644 mango-agent-control.patch "$pkgdir/usr/share/$pkgname/mango-agent-control.patch"
  install -Dm644 README.md "$pkgdir/usr/share/doc/$pkgname/README.md"
  install -Dm644 README.es.md "$pkgdir/usr/share/doc/$pkgname/README.es.md"
}
