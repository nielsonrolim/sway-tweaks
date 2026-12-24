#!/bin/sh
# O app num Sway headless, mexido pelo mouse: cada ajuste tem de chegar ao 40-sway-tweaks.conf e ao Sway.
# Roda dentro de um contêiner descartável com sway, grim, wtype e um cliente do zwlr_virtual_pointer_v1:
#   docker run --rm -v <bin>:/t/sway-tweaks:ro -v <vpointer>:/t/vp:ro -v <saída>:/out <imagem> sh /src/tests/headless.sh
# As posições dos cliques são as da tela de 1280x800 com o tema e as fontes da imagem de teste
# (swaydesk-smoke:debian13); /out recebe os prints de cada passo e o log.
set -u
# Nunca a sessão de quem roda: sem o barramento dele, o GApplication não acha a instância de verdade
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY SWAYSOCK I3SOCK DISPLAY
export WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman
out=${OUT:-/out}
fresh_home() { export HOME=$(mktemp -d); ours=$HOME/.config/sway/config.d/40-sway-tweaks.conf; }
fresh_home
fails=0
pass() { echo "PASS: $1"; }
fail() { echo "FAIL: $1"; fails=$((fails + 1)); }
check() { # check NOME comando...
    name=$1; shift
    if "$@"; then pass "$name"; else fail "$name"; fi
}
vp() { /t/vp --size 1280x800 "$@"; sleep 1.5; }
# O wtype perde a primeira tecla de cada chamada (o mapa de teclas ainda chegando): um End antes do texto
type_text() { wtype -k End "$1"; sleep 0.5; }
shot() { grim "$out/$1.png"; }

# Um Sway (com os argumentos dados) e o app nele; stop fecha os dois e limpa o runtime
start() {
    # Uma pasta de runtime por sessão: nada da anterior (socket, lock) fica no caminho
    export XDG_RUNTIME_DIR=$(mktemp -d)
    # O Sway usa o SWAYSOCK do ambiente quando esse arquivo não existe: o da sessão anterior apontaria para a
    # pasta já apagada, e o socket não abriria
    unset SWAYSOCK
    echo "=== sway $*" >>"$out/sway.log"
    sway "$@" >>"$out/sway.log" 2>&1 &
    sway_pid=$!
    # O socket deste Sway, pelo PID: o de uma sessão anterior do teste pode ter ficado na pasta
    s=$XDG_RUNTIME_DIR/sway-ipc.$(id -u).$sway_pid.sock
    for i in $(seq 100); do [ -S "$s" ] && break; sleep 0.2; done
    export SWAYSOCK=$s WAYLAND_DISPLAY=$(ls "$XDG_RUNTIME_DIR" | grep -x 'wayland-[0-9]*' | tail -1)
    swaymsg -q "output * mode 1280x800"
    /t/sway-tweaks >>"$out/app.log" 2>&1 &
    app_pid=$!
    # A janela pode demorar numa máquina ocupada; depois dela, a primeira leitura do config
    for i in $(seq 75); do swaymsg -t get_tree | grep -q '"app_id": "io.github.nielsonrolim.SwayTweaks"' && break; sleep 0.2; done
    sleep 2
}
stop() {
    kill "$app_pid" "$sway_pid" 2>/dev/null
    wait "$app_pid" "$sway_pid" 2>/dev/null
    rm -rf "$XDG_RUNTIME_DIR"
}
start
shot 1-plain-sway

# 1. Sway puro: a faixa oferece a linha de include; o clique acrescenta e recarrega
check "the app creates its own file" test -f "$ours"
vp move 134 124 click
sleep 2
check "the include line goes at the end of the user's config" sh -c "tail -1 '$HOME/.config/sway/config' | grep -qx 'include ~/.config/sway/config.d/\*'"
shot 2-included

# 2. A borda das janelas lado a lado: + na espessura
vp move 1241 82 click
check "the border is saved" grep -qx 'default_border normal 3' "$ours"
check "the border applies at once" sh -c 'swaymsg -t get_tree | grep -q "\"current_border_width\": 3"'

# O Restaurar aparece com a primeira mudança: o controle não pode sair de baixo do ponteiro parado
vp click
check "a second click with the pointer still adds one more" grep -qx 'default_border normal 4' "$ours"
shot 2-second-click

# O mesmo com um ponteiro só, parado, num ajuste que não mexe na janela do app: sem um movimento do Sway, o GTK só
# acha o controle se ele não tiver ficado insensível durante a gravação. (Cada vp cria um ponteiro novo, que já é um
# movimento; mudar a borda da própria janela também.)
/t/vp --size 1280x800 move 1241 128 sleep 300 click sleep 1500 click sleep 1500 click sleep 1500 click sleep 1500
check "four clicks with one still pointer all count" grep -qx 'default_floating_border normal 6' "$ours"
shot 2-still-pointer
# No ritmo da espera do app (400 ms), a gravação de um clique termina no meio do seguinte: o controle não pode voltar
# ao valor gravado. Uma falha aqui pode não se repetir a cada vez
/t/vp --size 1280x800 move 1241 128 sleep 300 $(for i in 1 2 3 4 5 6 7 8 9 10; do echo click sleep 380; done)
sleep 1.5
check "clicks at the pace of the saves all count" grep -qx 'default_floating_border normal 16' "$ours"

# 3. Espaçamentos: + entre janelas, depois restaurar
vp move 37 108 click
vp move 1240 82 click
check "the inner gap is saved" grep -qx 'gaps inner 1' "$ours"
shot 3-gaps
# O Restaurar fica à esquerda do controle
vp move 1119 82 click
check "restore removes the line" sh -c "! grep -q '^gaps' '$ours'"

# 4. Áreas de trabalho: o vai e volta e uma regra de flutuar
vp move 94 184 click
vp move 1233 125 click
check "back and forth is saved" grep -qx 'workspace_auto_back_and_forth yes' "$ours"
vp move 700 248 click
type_text 'foot.test-1'
vp move 1229 248 click
check "the float rule is saved anchored" grep -qx 'for_window \[app_id="^foot\[.\]test-1\$"\] floating enable' "$ours"
shot 4-float-rule

# 5. Um valor que não é app_id não vira linha (a regra do passo 4 desceu a entrada)
vp move 700 307 click
type_text 'x"] exec touch /tmp/pwned; [app_id="y'
vp move 1229 307 click
check "an injected app_id is refused" sh -c "! grep -q pwned '$ours' && [ ! -e /tmp/pwned ]"
shot 5-refused

# 6. Tirar a regra: o app pergunta antes do reload que isso pede
vp move 1238 258 click
shot 6-confirm
check "removing asks first" grep -q 'app_id="^foot\[.\]test-1\$"' "$ours"
vp move 774 454 click
sleep 1
check "removing after the answer takes the rule out" sh -c "! grep -q for_window '$ours'"
check "Sway still has the other settings after the reload" sh -c 'swaymsg -t get_tree | grep -q "\"current_border_width\": 4"'

echo "--- 40-sway-tweaks.conf"; cat "$ours"
stop

# 6b. Um clique antes da primeira leitura: os controles ainda mostram o que o GTK põe neles, e gravar dali trocaria a
# borda do usuário. Um FIFO no lugar do arquivo do app segura essa leitura (o config não o inclui: o Sway não espera)
fresh_home
mkdir -p "${ours%/*}" && mkfifo "$ours"
start
/t/vp --size 1280x800 move 1241 240 sleep 300 click sleep 800
shot 6b-before-the-first-read
timeout 5 sh -c ": >'$ours'" || fail "the first read was waiting for the FIFO"
sleep 2
check "a click before the first read saves nothing" sh -c "[ -p '$ours' ] || ! grep -q border '$ours'"
shot 6b-after
stop

# 7. Sway aberto com -c: a linha vai para esse arquivo, e nada de ~/.config/sway/config
fresh_home
mkdir -p "$HOME/dots"
cp /etc/sway/config "$HOME/dots/sway.conf"
start -c "$HOME/dots/sway.conf"
shot 7-sway-c
vp move 134 124 click
sleep 2
check "with sway -c the include goes into that file" sh -c "tail -1 '$HOME/dots/sway.conf' | grep -qx 'include ~/.config/sway/config.d/\*'"
check "with sway -c no other config is created" test ! -e "$HOME/.config/sway/config"
# Depois do reload, o Sway lê o arquivo do app: a borda + do topo da página (sem a faixa) já grava e aplica
vp move 1241 82 click
check "with sway -c the app's file is read after the include" sh -c 'swaymsg -t get_tree | grep -q "\"current_border_width\": 3"'
shot 7-sway-c-after
# Duas mudanças seguidas: a segunda espera a gravação da primeira, e o arquivo fica com as duas
/t/vp --size 1280x800 move 1241 82 click
/t/vp --size 1280x800 move 1241 128 click
sleep 4
check "two changes in a row both stay in the file" sh -c "grep -qx 'default_border normal 4' '$ours' && grep -qx 'default_floating_border normal 3' '$ours'"
shot 7-two-changes
stop

# 9. Sway aberto com -c num arquivo do sistema: a linha iria para um arquivo que este Sway não lê; só mostra
fresh_home
start -c /etc/sway/config
shot 9-sway-c-etc
vp move 134 124 click
sleep 2
check "with sway -c /etc/... nothing is written outside the app's file" test ! -e "$HOME/.config/sway/config"
stop

# 8. O config do i3 (lido pelo Sway sem um config próprio): só mostra a linha, não grava nada
fresh_home
mkdir -p "$HOME/.i3"
cp /etc/sway/config "$HOME/.i3/config"
before=$(md5sum <"$HOME/.i3/config")
start
shot 8-i3-config
vp move 134 124 click
sleep 2
check "an i3 config is left alone" sh -c "[ \"\$(md5sum <'$HOME/.i3/config')\" = '$before' ] && [ ! -e '$HOME/.config/sway/config' ]"
stop

# 11. Uma gravação lenta (o sway -C de uma máquina ocupada): o que se muda durante ela também conta
fresh_home
mkdir -p "$HOME/.config/sway" "$HOME/bin"
cp /etc/sway/config "$HOME/.config/sway/config"
real=$(command -v sway)
printf '#!/bin/sh\ncase " $* " in *" -C "*) sleep 1.2 ;; esac\nexec %s "$@"\n' "$real" >"$HOME/bin/sway"
chmod +x "$HOME/bin/sway"
PATH=$HOME/bin:$PATH
start
# A faixa do include: clicada com a borda ainda gravando, ela espera e acrescenta a linha
one() { /t/vp --size 1280x800 "$@"; }
one move 1241 176 sleep 300 click sleep 700 move 134 124 sleep 200 click sleep 200
sleep 5
check "the include line asked for during a save is added" sh -c "tail -1 '$HOME/.config/sway/config' | grep -qx 'include ~/.config/sway/config.d/\*'"
shot 11-include-during-a-save
# Dois ajustes, o segundo mudado com o primeiro gravando
one move 1241 82 sleep 300 click sleep 1000 click sleep 1000 click sleep 100 move 1241 128 sleep 100 click sleep 100 click
sleep 4
check "clicks on two settings during slow saves all count" sh -c "grep -qx 'default_border normal 6' '$ours' && grep -qx 'default_floating_border normal 4' '$ours'"
shot 11-two-settings
# Fechar com uma gravação em curso e outra mudança à espera
one move 1241 128 sleep 300 click sleep 700 click sleep 100
swaymsg -q '[app_id="io.github.nielsonrolim.SwayTweaks"] kill'
sleep 4
check "a change made just before closing is saved" grep -qx 'default_floating_border normal 6' "$ours"
check "the app ends after that save" sh -c "! kill -0 $app_pid 2>/dev/null || grep -q 'State:.Z' /proc/$app_pid/status"
stop
PATH=${PATH#*:}

# 10. Organização automática no Sway puro: Espiral e depois Nenhuma, na mesma janela. O autotiling falso demora
# para virar "autotiling" (como o Python começando): o app tem de achá-lo ao parar, não no retrato de antes
fresh_home
mkdir -p "$HOME/.config/sway" "$HOME/bin"
cp /etc/sway/config "$HOME/.config/sway/config"
echo 'include ~/.config/sway/config.d/*' >>"$HOME/.config/sway/config"
printf '#!/bin/bash\nsleep 1\nexec -a autotiling sleep 100000\n' >"$HOME/bin/autotiling"
chmod +x "$HOME/bin/autotiling"
PATH=$HOME/bin:$PATH
start
vp move 94 184 click
vp move 1220 166 click
vp move 1218 251 click
sleep 3
check "Spiral starts one autotiling" sh -c "[ \$(pgrep -u $(id -u) -f '^autotiling' | wc -l) = 1 ] && grep -qx 'exec autotiling' '$ours'"
shot 10-spiral
# As áreas de trabalho: desligar "em todas" começa com a 1; marcar a 3 reinicia com a lista nova
vp move 1234 208 click
sleep 3
check "turning every workspace off keeps it to workspace 1" sh -c "grep -qx 'exec autotiling -w 1' '$ours' && [ \$(pgrep -u $(id -u) -f '^autotiling' | wc -l) = 1 ]"
shot 10-listed
# A única marcada não se desmarca: a lista vazia valeria em todas, o contrário do pedido
vp move 216 241 click
sleep 3
check "the only ticked workspace cannot be unticked" grep -qx 'exec autotiling -w 1' "$ours"
vp move 300 241 click
sleep 3
check "ticking workspace 3 restarts with both" sh -c "grep -qx 'exec autotiling -w 1 3' '$ours' && [ \$(pgrep -u $(id -u) -f '^autotiling' | wc -l) = 1 ]"
vp move 1220 166 click
vp move 1218 216 click
sleep 3
check "None, in the same window, stops it" sh -c "[ \$(pgrep -u $(id -u) -f '^autotiling' | wc -l) = 0 ] && ! grep -q '^exec' '$ours'"
shot 10-auto
pkill -u "$(id -u)" -f '^autotiling'
stop
PATH=${PATH#*:}

echo "failures: $fails"
[ "$fails" -eq 0 ]
