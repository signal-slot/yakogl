#define HIGHP_OR_DEFAULT highp
precision mediump float;
varying vec3 vertex_normal;
varying vec4 vertex_position;

void main(void)
{
    const vec4 OutlineColor = vec4(0.0, 0.0, 0.0, 1.0);
    const vec2 OutlineThickness = vec2(0.1, 0.4);
    const vec4 BaseColor = vec4(0.0, 0.3, 0.0, 1.0);
    const vec4 LightColor = vec4(1.0, 1.0, 1.0, 1.0);
    const vec4 LightSourcePosition = vec4(4.0, 3.0, 1.0, 1.0);
    vec4 fragColor = BaseColor;
    vec3 vertex_light = LightSourcePosition.xyz - vertex_position.xyz;
    vec3 N = normalize(vertex_normal);
    vec3 L = normalize(vertex_light);
    float NdotL = dot(N, L);
    float maxNdotL = max(NdotL, 0.0);
    vec3 V = normalize(-vertex_position.xyz);
    if (dot(V, N) <
        mix(OutlineThickness.x, OutlineThickness.y, maxNdotL)) {
        fragColor = LightColor * OutlineColor;
    }
    gl_FragColor = vec4(fragColor.xyz, 1.0);
}
