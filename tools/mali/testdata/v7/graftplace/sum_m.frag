precision mediump float;
varying vec4 v;
uniform vec3 w;
void main() {
    vec3 h = v.xyz;
    vec3 n = h * 2.0;
    vec3 c = n + (h = w);
    gl_FragColor = vec4(c, h.y);
}
