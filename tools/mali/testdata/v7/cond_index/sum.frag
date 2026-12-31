precision highp float;
varying highp vec4 v;
uniform vec4 u[3];
uniform vec4 h;
uniform vec4 w;
uniform int n;
void main() {
    gl_FragColor = v;
    if (u[n + 1].z <= length(vec3(h.x, w.y, v.z))) gl_FragColor = v.yxzw;
}
