precision mediump float;
varying vec4 v;
uniform mat3 m;
uniform vec3 w;
void main() {
    vec3 h = v.xyz;
    h.x += w.y;
    vec3 n = h;
    vec4 c = vec4(m * n, (h = w).x);
    gl_FragColor = c * h.y;
}
