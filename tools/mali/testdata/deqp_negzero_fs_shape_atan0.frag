precision highp float; varying vec2 a2; void main() { const vec2 g = atan(vec2(1.25, 0.0)); gl_FragColor = vec4(a2.x != g.y ? 1.0 : 0.5, 0.0, 0.0, 1.0); }
