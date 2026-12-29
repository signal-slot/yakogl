precision mediump float;
varying vec4 v_clip;
vec4 pack(float d) {
    vec4 e = fract(d * vec4(1.0, 255.0, 65025.0, 16581375.0));
    e -= e.yzww * vec4(1.0 / 255.0, 1.0 / 255.0, 1.0 / 255.0, 0.0);
    return e;
}
void main() {
    gl_FragColor = pack(v_clip.z / v_clip.w * 0.5 + 0.5);
}
