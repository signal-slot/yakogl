#version 100
/* glbump_height (fragment): a height map sampled at the texture coordinate
 * and at one step in x and in y, the two differences bending the normal along
 * the tangent and the bitangent, then a Blinn-Phong colour with a constant
 * light (ambient + diffuse + specular, shininess 100). The shape of the
 * pair glmark2-es2's bump:bump-render=height draws, with its constants
 * folded in as glmark2 adds them (light position 20,20,10, half vector,
 * step 1/1024); an original rewrite, no glmark2 text. */
precision mediump float;
uniform sampler2D HeightMap;

varying highp vec2 TextureCoord;
varying vec3 NormalEye;
varying vec3 TangentEye;
varying vec3 BitangentEye;

const vec4 LightSourcePosition = vec4(20.000000, 20.000000, 10.000000, 1.000000);
const vec3 LightSourceHalfVector = vec3(0.523424, 0.523424, 0.673024);
const float TextureStepX = 0.000977;
const float TextureStepY = 0.000977;

void main(void)
{
    const vec4 LightAmbient = vec4(0.1, 0.1, 0.1, 1.0);
    const vec4 LightDiffuse = vec4(0.8, 0.8, 0.8, 1.0);
    const vec4 LightSpecular = vec4(0.8, 0.8, 0.8, 1.0);
    const vec4 MatSpecular = vec4(0.2, 0.2, 0.2, 1.0);
    const float Shininess = 100.0;
    const float height_factor = 13.0;

    float h0 = texture2D(HeightMap, TextureCoord).x;
    float hx = texture2D(HeightMap, TextureCoord + vec2(TextureStepX, 0.0)).x;
    float hy = texture2D(HeightMap, TextureCoord + vec2(0.0, TextureStepY)).x;
    vec2 dh = vec2(hx - h0, hy - h0);

    vec3 N = NormalEye - height_factor * dh.x * TangentEye -
                         height_factor * dh.y * BitangentEye;
    N = normalize(N);

    vec3 L = normalize(LightSourcePosition.xyz);
    vec3 H = normalize(LightSourceHalfVector);

    vec4 diffuse = LightDiffuse * max(dot(N, L), 0.0);
    vec4 ambient = LightAmbient;
    vec4 specular = MatSpecular * LightSpecular *
                    pow(max(dot(N, H), 0.0), Shininess);

    gl_FragColor = ambient + specular + diffuse;
}
