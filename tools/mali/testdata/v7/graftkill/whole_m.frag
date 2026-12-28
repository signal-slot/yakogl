precision mediump float;
varying vec4 v;
uniform mat3 m;
uniform vec3 w;
void main() {
    vec3 h = v.xyz;
    vec3 n = h * 2.0;
    vec3 t = m * n;
    vec4 c = vec4(t, (h = w).x);
    gl_FragColor = c * h.y;
}
