precision mediump float;
varying vec4 v;
uniform vec3 w;
uniform vec3 u;
void main() {
    float n = v.x * 3.0;
    vec3 c = n > 0.5 ? w : u;
    gl_FragColor = vec4(c, 1.0);
}
