precision mediump float;
varying vec4 v;
uniform vec3 w;
uniform vec3 u;
void main() {
    vec3 n = v.xyz * 3.0;
    vec3 c = n * (v.w > 0.5 ? w : u);
    gl_FragColor = vec4(c, 1.0);
}
