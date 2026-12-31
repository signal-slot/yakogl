precision mediump float;
varying mediump vec4 v;
uniform vec4 u[3];
uniform mat3 m;
uniform vec4 h;
uniform vec4 w;
uniform int n;
uniform bool q;
void main() {
    gl_FragColor = v;
    if (q && m[1].x > max(vec2(h.x, v.y), w.xy).y) gl_FragColor = v.yxzw;
}
