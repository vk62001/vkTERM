#!/usr/bin/env python3
"""Genera tests/captures/sintetico.{bin,json}: secuencias VT clásicas, con un punto de
control al final de cada sección. Sustituye a vttest, que no está instalado aquí."""
import json, sys, pathlib

E = "\x1b"
CSI = E + "["
sections = []

def sec(name, s):
    sections.append((name, s))

sec("decaln y borrado parcial", E + "#8" + CSI + "5;10H" + CSI + "1J" + CSI + "20;50H" + CSI + "0J" + CSI + "10;1H" + CSI + "2K")
sec("región de desplazamiento", CSI + "2J" + CSI + "H" + "".join(f"fila {i:02}\r\n" for i in range(1, 29)) + CSI + "5;15r" + CSI + "5;1H" + E + "M" + E + "M" + CSI + "15;1H" + E + "D" + E + "D" + CSI + "8;1H" + CSI + "2L" + CSI + "12;1H" + CSI + "3M" + CSI + "r")
sec("insertar y borrar caracteres", CSI + "2J" + CSI + "H" + "abcdefghijklmnopqrstuvwxyz" + CSI + "1;5H" + CSI + "3@" + "XYZ" + CSI + "1;15H" + CSI + "4P" + CSI + "1;20H" + CSI + "5X")
sec("ancho en el borde", CSI + "2J" + CSI + "H" + "x" * 99 + "中" + "fin" + "\r\n" + "y" * 98 + "😀" + "z")
sec("tabuladores", CSI + "2J" + CSI + "H" + "a\tb\tc\r\n" + CSI + "3g" + CSI + "2;5H" + E + "H" + CSI + "2;30H" + E + "H" + "\r" + "\tT1\tT2\r\n" + CSI + "0g")
sec("modo origen", CSI + "2J" + CSI + "10;20r" + CSI + "?6h" + CSI + "1;1H" + "origen" + CSI + "?6l" + CSI + "r" + CSI + "1;1H" + "arriba")
sec("SGR", CSI + "2J" + CSI + "H" + CSI + "1mnegrita" + CSI + "22m " + CSI + "2mtenue" + CSI + "22m " + CSI + "3mcursiva" + CSI + "23m " + CSI + "4msub" + CSI + "4:3mrizado" + CSI + "24m " + CSI + "7minverso" + CSI + "27m " + CSI + "9mtachado" + CSI + "29m\r\n" + CSI + "38;5;196mrojo256" + CSI + "48;2;10;200;30mfondo-rgb" + CSI + "0m " + CSI + "38:2::255:128:0mcolon-rgb" + CSI + "0m " + CSI + "91mbrillante" + CSI + "0m")
sec("pantalla alternativa", CSI + "2J" + CSI + "H" + "principal" + CSI + "?1049h" + CSI + "2J" + CSI + "5;5H" + "alternativa" + CSI + "?1049l" + " vuelta")
sec("modo inserción", CSI + "2J" + CSI + "H" + "12345" + CSI + "1;3H" + CSI + "4h" + "AB" + CSI + "4l")
sec("sin ajuste de línea", CSI + "2J" + CSI + "H" + CSI + "?7l" + "w" * 120 + CSI + "?7h" + "\r\n" + "q" * 105)
sec("REP, CHA, VPA, HPA", CSI + "2J" + CSI + "H" + "r" + CSI + "9b" + CSI + "20G" + "cha" + CSI + "6d" + "vpa" + CSI + "40`" + "hpa")
sec("combinantes y ZWJ", CSI + "2J" + CSI + "H" + "é ǟ 中́ 👨‍👩‍👧 👍🏽 ❤️ 🇲🇽|")
sec("guardar y restaurar cursor", CSI + "2J" + CSI + "3;3H" + CSI + "1;31m" + E + "7" + CSI + "10;10H" + CSI + "0m" + "lejos" + E + "8" + "aquí" + CSI + "0m")
sec("juego de líneas DEC", CSI + "2J" + CSI + "H" + E + "(0" + "lqqqqk\r\nx    x\r\nmqqqqj" + E + "(B" + " ascii")
sec("título y OSC 8", E + "]2;título de prueba" + E + "\\" + CSI + "2J" + CSI + "H" + E + "]8;;https://example.org" + E + "\\" + "enlace" + E + "]8;;" + E + "\\")

out = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "tests/captures")
data, cps = b"", []
for name, s in sections:
    data += s.encode()
    cps.append(len(data))
(out / "sintetico.bin").write_bytes(data)
(out / "sintetico.json").write_text(json.dumps({
    "nombre": "sintetico", "programa": "scripts/gen-sintetico.py", "cols": 100, "rows": 30,
    "puntos_de_control": cps, "secciones": [n for n, _ in sections], "bytes": len(data),
    "respondedor": "ninguno (secuencias fijas)",
}, ensure_ascii=False, indent=2))
print(f"sintetico: {len(data)} bytes, {len(cps)} secciones")
