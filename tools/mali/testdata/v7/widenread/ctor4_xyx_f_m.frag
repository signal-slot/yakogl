precision mediump float;
varying vec2 a;
varying vec3 k;
void main() {
    mat4 q = mat4(k, 1.0, k.yzx, 0.5, k.zxy, 0.25, k, 1.0);
    vec4 w = a.xyxy;
    gl_FragColor = q * w;
}
