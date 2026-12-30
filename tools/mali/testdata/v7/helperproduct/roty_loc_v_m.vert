precision mediump float;
attribute vec4 pos;
attribute vec4 v;
varying vec4 w;
uniform vec4 u;
vec3 r(vec3 t, float a) {
    float c = cos(a);
    float s = sin(a);
    return mat3(c, 0.0, -s, 0.0, 1.0, 0.0, s, 0.0, c) * t;
}
void main() {
    vec3 p = v.xyz * 2.0;
    vec3 z = r(p, v.w);
    w = vec4(z, 1.0);
    gl_Position = pos;
}
