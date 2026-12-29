precision mediump float;
varying vec4 v;
uniform vec3 w;
uniform vec3 u;
void main() {
    float n = v.x * 3.0;
    float k = v.y * 5.0;
    vec3 c = n > 0.5 ? (k > 0.25 ? w : u) : v.xyz;
    gl_FragColor = vec4(c, 1.0);
}
