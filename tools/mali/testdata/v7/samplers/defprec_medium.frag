/* a precision statement makes both sampler types mediump, in a highp shader: written for this set */
precision highp float;
precision mediump sampler2D;
precision mediump samplerCube;
varying highp vec3 v_dir;
uniform sampler2D u_flat;
uniform samplerCube u_round;
uniform vec4 u_tint;
void main() {
    gl_FragColor = texture2D(u_flat, v_dir.xy) * u_tint + textureCube(u_round, v_dir);
}
