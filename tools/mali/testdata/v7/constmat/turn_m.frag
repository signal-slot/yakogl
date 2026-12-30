precision mediump float;
varying vec4 v;

void main() {
    gl_FragColor = vec4(mat2(cos(0.5), sin(0.5), -sin(0.5), cos(0.5)) * v.xy, v.zw);
}
