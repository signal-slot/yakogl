precision highp float; varying vec2 a2; uniform vec4 u; void main() { vec4 c = u; if (a2.y > 0.5) { if (a2.x < c.y) c = vec4(1.0); } else { c = vec4(a2.y * 0.0); } gl_FragColor = c; }
