precision highp float;
varying vec4 v;
uniform vec4 u;
vec2 r(vec2 t, float a) { return mat2(cos(a), sin(a), -sin(a), cos(a)) * t; }
void main() {
    gl_FragColor = vec4(r(v.xy, 0.5), 0.0, 1.0);
}
