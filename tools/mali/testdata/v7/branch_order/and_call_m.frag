precision mediump float;
varying mediump vec4 v;
uniform vec4 u[3];
uniform mat3 m;
uniform vec4 h;
uniform vec4 w;
uniform int n;
uniform bool q;
float f(vec2 p) {
    return p.x > 0.5 ? p.y * 2.0 : p.x + 1.0;
}
void main() {
    gl_FragColor = v;
    if (q && h.x > f(w.xy)) gl_FragColor = v.yxzw;
}
