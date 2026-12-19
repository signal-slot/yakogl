#version 100
/* glbump_height (vertex): the vertex stage of a height-map bump scene that
 * lights per fragment: position, texcoord, normal and tangent attributes, a
 * model-view-projection matrix and a normal matrix, and four varyings (a
 * texture coordinate, a normal, a tangent and a bitangent). The shape of the
 * pair glmark2-es2's bump:bump-render=height draws; an original rewrite, no
 * glmark2 text. */
attribute vec3 position;
attribute vec2 texcoord;
attribute vec3 normal;
attribute vec3 tangent;

uniform mat4 ModelViewProjectionMatrix;
uniform mat4 NormalMatrix;

varying vec2 TextureCoord;
varying vec3 NormalEye;
varying vec3 TangentEye;
varying vec3 BitangentEye;

void main(void)
{
    TextureCoord = texcoord;
    NormalEye = normalize(vec3(NormalMatrix * vec4(normal, 1.0)));
    TangentEye = normalize(vec3(NormalMatrix * vec4(tangent, 1.0)));
    BitangentEye = normalize(vec3(NormalMatrix * vec4(cross(normal, tangent), 1.0)));
    gl_Position = ModelViewProjectionMatrix * vec4(position, 1.0);
}
