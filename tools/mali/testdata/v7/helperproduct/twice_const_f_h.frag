precision highp float;
varying vec4 v;
uniform vec4 u;
vec2 r(vec2 t) { return mat2(0.8, 0.6, -0.6, 0.8) * t + t; }
void main() {
    gl_FragColor = vec4(r(v.xy), 0.0, 1.0);
}
