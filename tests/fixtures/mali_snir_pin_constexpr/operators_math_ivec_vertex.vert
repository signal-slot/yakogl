precision highp int;
attribute highp vec4 dEQP_Position;
varying float v_out0;
int out0;


void main()
{
    const ivec3 a = ivec2(5-1, 4).xxy + ivec4(1*3, 9/3, 1+2, 8/4).xyz;
    out0 = a.x + a.y + a.z;
    gl_Position = dEQP_Position;
v_out0 = float(out0);

}
