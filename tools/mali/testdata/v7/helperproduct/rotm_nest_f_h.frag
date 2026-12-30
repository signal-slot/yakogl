precision highp float;
varying vec4 v;
uniform vec4 u;
mat2 rm(float a) {
    float c = cos(a);
    float s = sin(a);
    return mat2(c, s, -s, c);
}
vec2 r(vec2 t, float a) { return rm(a) * t; }
void main() {
    gl_FragColor = vec4(r(r(v.xy, u.x), 0.5), 0.0, 1.0);
}
