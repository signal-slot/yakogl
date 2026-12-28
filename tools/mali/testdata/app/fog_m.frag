precision mediump float;
varying vec3 v_world;
varying vec3 v_normal;
varying vec2 v_uv;
uniform sampler2D u_albedo;
uniform vec3 u_eye;
uniform vec3 u_fogColor;
uniform vec3 u_fogRange;
uniform int u_fogMode;
float fogFactor(float d) {
    if (u_fogMode == 0) {
        return clamp((u_fogRange.y - d) / (u_fogRange.y - u_fogRange.x), 0.0, 1.0);
    } else if (u_fogMode == 1) {
        return exp(-u_fogRange.z * d);
    }
    float f = u_fogRange.z * d;
    return exp(-f * f);
}
void main() {
    vec4 c = texture2D(u_albedo, v_uv);
    float d = length(u_eye - v_world);
    gl_FragColor = vec4(mix(u_fogColor, c.rgb, fogFactor(d)), c.a);
}
