/* a precision statement makes both sampler types highp, in a mediump shader: written for this set */
precision mediump float;
precision highp sampler2D;
precision highp samplerCube;
varying highp vec3 v_dir;
uniform sampler2D u_flat;
uniform samplerCube u_round;
uniform vec4 u_tint;
void main() {
    gl_FragColor = texture2D(u_flat, v_dir.xy) * u_tint + textureCube(u_round, v_dir);
}
