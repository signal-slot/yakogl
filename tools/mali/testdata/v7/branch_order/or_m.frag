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
    if (q || h.x > length(vec3(h.x, w.y, v.z))) gl_FragColor = v.yxzw;
}
