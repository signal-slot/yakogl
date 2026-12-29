precision mediump float;
varying vec4 v;
uniform vec3 w;
void main() {
    vec3 h = v.xyz;
    float n = h.x * 2.0;
    vec4 c = vec4(n, (h = w).x, v.zw);
    gl_FragColor = c * h.y;
}
