precision mediump float;
varying vec4 v;
uniform vec3 w;
uniform vec3 u;
void main() {
    vec3 h = v.xyz * 3.0;
    vec3 n = h * 2.0;
    vec3 c = (n + (h = w)).x > 0.5 ? h : u;
    gl_FragColor = vec4(c, 1.0);
}
