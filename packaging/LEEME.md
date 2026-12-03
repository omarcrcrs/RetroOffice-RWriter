# Paquetes

Cómo se hacen y se publican los paquetes de `rwriter`. Los dos se llaman como el comando.

## Antes: la versión en GitHub

Los dos paquetes parten de una versión marcada en GitHub. Desde la carpeta del proyecto, con todo ya subido:

```
git tag v0.1.0
git push origin v0.1.0
```

El número es el de `version` en el `Cargo.toml` de la raíz, con una `v` delante. Para una versión nueva se cambia ahí, en `pkgver` del `PKGBUILD`, y se marca de nuevo.

## Arch y CachyOS: el `PKGBUILD`

`packaging/aur/PKGBUILD` es la receta. Descarga el código de la versión marcada, lo compila, corre las pruebas e instala `rwriter` en `/usr/bin`.

Probarlo en tu máquina, con la versión ya marcada en GitHub:

```
cd packaging/aur
updpkgsums          # escribe la suma del archivo descargado en lugar de SKIP (paquete pacman-contrib)
makepkg -si         # compila e instala con pacman
```

Publicarlo en el AUR, para que cualquiera lo instale con `yay -S rwriter` o `paru -S rwriter`:

1. Crear una cuenta en <https://aur.archlinux.org> y ponerle tu clave SSH pública.
2. `git clone ssh://aur@aur.archlinux.org/rwriter.git` (el repositorio nace vacío).
3. Copiar ahí el `PKGBUILD`, ya con su suma, y generar `makepkg --printsrcinfo > .SRCINFO`.
4. `git add PKGBUILD .SRCINFO`, `git commit` y `git push`.

`sudo pacman -S rwriter` a secas solo funcionará si un mantenedor de Arch lo adopta en los repositorios oficiales; el AUR es el paso previo.

Este `PKGBUILD` no lo pude correr con `makepkg`, porque no trabajo en Arch: sus órdenes de `cargo` sí las corrí una por una, y sigue la guía de Arch para paquetes de Rust. La primera prueba de verdad es tu `makepkg -si`.

## Debian y Ubuntu: el `.deb`

Se hace con `cargo-deb`, que lee sus datos de `crates/retro-writer/Cargo.toml` (la parte `[package.metadata.deb]`):

```
cargo install cargo-deb --locked
cargo deb -p retro-writer
```

El paquete queda en `target/debian/rwriter_0.1.0-1_amd64.deb`. Se instala con:

```
sudo apt install ./rwriter_0.1.0-1_amd64.deb
```

Para repartirlo se adjunta a la versión en GitHub (en la página de la versión, "Attach binaries"). El README ya apunta ahí.

- Un `.deb` sirve para el sistema donde se compiló y los más nuevos. El que acompaña a esta versión se hizo en Ubuntu 24.04: sirve ahí, en versiones posteriores y en Debian 13.
- `sudo apt install rwriter` a secas pide un repositorio: un PPA de Ubuntu o uno propio. Es un paso posterior.
- El correo del responsable en `Cargo.toml` es el genérico de GitHub; puedes poner el tuyo.
