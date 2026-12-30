precision highp float;
varying vec4 v;
uniform vec4 u;
uniform mat2 m2;
vec2 r(vec2 t) { return m2 * t; }
void main() {
    gl_FragColor = vec4(r(r(v.xy)), 0.0, 1.0);
}
