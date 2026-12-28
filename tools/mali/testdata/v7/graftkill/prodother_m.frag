precision mediump float;
varying vec4 v;
uniform mat3 m;
uniform vec3 w;
float other;
vec3 g3;
void main() {
    g3 = v.xyz;
    vec3 n = g3 * 2.0;
    gl_FragColor = vec4(m * n, (other = w.x)) * other;
}
