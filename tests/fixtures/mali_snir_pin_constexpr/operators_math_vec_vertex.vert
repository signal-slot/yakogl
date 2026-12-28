precision highp float;
attribute highp vec4 dEQP_Position;
varying float out0;


void main()
{
    const vec3 a = (vec4(1.0, 2.0, 3.0, 4.0).zyx * vec3(1.0, 1.5, 3.0).xyz).xzy + (vec2(5.0)/vec2(2.5)).xxy;
    out0 = a.x + a.y + a.z;
    gl_Position = dEQP_Position;

}
