precision mediump float;
varying vec4 v;
uniform vec3 w;
void main() {
    float n = v.x * 2.0;
    float c = n + (v.w > w.x ? w.y : v.x * w.z);
    gl_FragColor = vec4(c);
}
