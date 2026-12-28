precision mediump float;
varying vec4 v;
uniform mat3 m;
uniform vec3 w;
void main() {
    vec3 h = v.xyz;
    vec3 n = h * 2.0;
    vec4 c = vec4(normalize(m * n), (h = w).x);
    gl_FragColor = c * h.y;
}
