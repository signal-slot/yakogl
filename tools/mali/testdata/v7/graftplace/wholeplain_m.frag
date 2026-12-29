precision mediump float;
varying vec4 v;
uniform mat3 m;
uniform vec3 w;
void main() {
    vec3 h = v.xyz * 3.0;
    vec3 t = m * h;
    vec4 c = vec4(t, (h = w).x);
    gl_FragColor = c * h.y;
}
